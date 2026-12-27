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
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const check = value => requireLedger(value, "contract-proof");
const positive = n => Number.isSafeInteger(n) && n > 0;
const historical = { platformRate: () => true };
const same = (a, b) => commitment("contract-field", a) === commitment("contract-field", b);

function field(input, key) {
  check(input && typeof input === "object");
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, fields) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === fields.length);
  return Object.fromEntries(fields.map(name => [name, field(input, name)]));
}

function list(input, minimum, copy) {
  check(Array.isArray(input) && Object.getPrototypeOf(input) === Array.prototype && input.length >= minimum &&
    input.length <= 64 && Reflect.ownKeys(input).length === input.length + 1);
  return Object.freeze(Array.from({ length: input.length }, (_, i) => copy(field(input, i))));
}

function executor(input) {
  const delegated = field(input, "mode") === "delegated";
  const actor = exact(input, ["mode", "signer", "principal", ...(delegated ? ["capability_id", "chain_hash"] : [])]);
  check(publicKey(actor.signer) && publicKey(actor.principal) && (delegated ?
    actor.signer !== actor.principal && identifier(actor.capability_id) && graphId(actor.chain_hash) :
    actor.mode === "direct" && actor.signer === actor.principal));
  return Object.freeze(actor);
}

// The aggregate is an address for the exact ordered execution references.
// Each component retains its own executor set and signed approval proof.
// Do not merge overlapping principals or treat them as a new quorum.
export function joinedContract(input) {
  const ids = new Set();
  const components = list(input, 2, value => {
    const part = exact(value, ["id", "order", "attempt", "position", "epoch", "action", "actors", "unbounded"]);
    check(graphId(part.id) && !ids.has(part.id) && graphId(part.order) && positive(part.attempt) &&
      positive(part.epoch) && Number.isSafeInteger(part.position) && part.position >= 0 && part.position < 64 &&
      ["execute", "continue", "resume"].includes(part.action) && typeof part.unbounded === "boolean");
    ids.add(part.id);
    part.actors = list(part.actors, 1, executor);
    check(new Set(part.actors.map(a => a.principal)).size === part.actors.length &&
      new Set(part.actors.map(a => a.signer)).size === part.actors.length);
    return Object.freeze(part);
  });
  const contract = Object.freeze({
    id: commitment("joined-contract", components),
    order: commitment("joined-order", components.map(c => c.order)),
    attempt: 1, position: 0, epoch: 1, action: "execute", actors: components[0].actors,
    unbounded: components.some(c => c.unbounded), components,
  });
  // Leave room for the legs, object manifest, postings and checkpoint
  // within the public verifier's 512 KiB recording limit.
  check(new TextEncoder().encode(JSON.stringify(contract)).length <= 240 * 1024);
  return contract;
}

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
async function verifyComponent(proof, contract, at, join) {
  const { id, order, position, epoch, attempt, action, actors, unbounded } = contract;
  check(graphId(id) && graphId(order) && positive(epoch) && positive(attempt) &&
    Number.isSafeInteger(position) && position >= 0 && ["execute", "continue", "resume"].includes(action));
  const { record, signature, approvals, submissions, prior } = proof;
  const terms = contractTerms(record, historical);
  check((terms.expires === null || at < terms.expires) &&
    contractGraph({ record: terms, signature }).id === id && unbounded === terms.unbounded &&
    await verifies(terms.creator, signature, "contract-create", terms));
  const plan = stagePlan(terms.template, historical);
  check(position < plan.length);
  const all = plan[position].stages.flatMap(s => s.ops);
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
    // Joined authority applies to exactly this frontier. It cannot be
    // extracted into a standalone transaction or silently continued.
    if (join) check(!automatic && Array.isArray(command.join) && same(command.join, join));
    else check(!Object.hasOwn(command, "join"));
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
  return { terms, all };
}

export async function verifyContractProof(proposal, contract, at, cycle) {
  const proof = JSON.parse(proposal.contract_proof);
  const proposed = commitment("intent", proposal.intent), unit = proposal.intent.unit;
  check(cycle === undefined || cycle === cycleId(contract));
  let intent;
  if (Object.hasOwn(contract, "components")) {
    const aggregate = joinedContract(contract.components);
    check(cycle === cycleId(aggregate) && same(contract, aggregate));
    const { components } = exact(proof, ["components"]);
    check(Array.isArray(components) && components.length === aggregate.components.length);
    const join = aggregate.components.map(({ id, epoch, position }) => ({ contract: id, epoch, index: position }));
    const all = [];
    let firstUnit, expires = null;
    for (const [index, member] of aggregate.components.entries()) {
      const checked = await verifyComponent(components[index], member, at, join);
      const terms = checked.terms;
      firstUnit ??= terms.unit;
      if (terms.expires !== null && (expires === null || terms.expires < expires)) expires = terms.expires;
      all.push(...checked.all.map(op => ({ ...op, unit: op.unit ?? terms.unit })));
      check(all.length <= 64);
    }
    intent = cycleIntent(aggregate, { unit: firstUnit, expires }, all, unit);
  } else {
    check(!Object.hasOwn(proof, "components"));
    const { terms, all } = await verifyComponent(proof, contract, at);
    intent = cycle === undefined ? executionIntent(contract, terms, all) : cycleIntent(contract, terms, all, unit);
  }
  check(proposed === commitment("intent", intent) && at < intent.valid_until);
  return true;
}
