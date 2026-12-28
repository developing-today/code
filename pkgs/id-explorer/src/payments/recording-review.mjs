// #32538. Private host tools only. The ordinary journal publisher never
// consults this adapter. No client selects a policy, approval or signature.
import { commitment, verifies } from "./signing.mjs";
import { graphId } from "./evidence.mjs";
import { identifier, publicKey } from "./stage.mjs";

function check(ok) {
  if (!ok) throw Error("Recording review unavailable");
}

function capture(ledger, id) {
  const { unit, policy: { operator, authority } } = ledger;
  check(identifier(unit) && graphId(id) && publicKey(operator) && publicKey(authority));
  // Once journal publication starts there is no safe way to turn an
  // already disclosed amount into an undisclosed one.
  check(!ledger.read("SELECT 1 AS present FROM ledger_recordings WHERE tx_id=?", id));
  const { ops, signature, reversed_by, ...record } = ledger.transaction(id) ?? {};
  check(record.status === "settled" && record.tx_id === id && record.unit === unit &&
    record.authority === authority && !reversed_by && !record.bundle && !record.contract &&
    ops?.length === 1 && ops[0].kind === "transfer" && !ops[0].contingent);
  const proposal = ledger.load("proposal:" + id);
  const intent = proposal?.intent;
  check(intent?.unit === unit && intent.submission_id === record.submission_id &&
    commitment("intent", intent) === record.intent_hash &&
    commitment("transaction", { unit, caller: intent.caller, nonce: intent.idempotency_key,
      intentHash: record.intent_hash }) === id &&
    commitment("intent", { ...intent, ops }) === record.intent_hash &&
    (record.proposal_hash === undefined || commitment("proposal", proposal) === record.proposal_hash));
  const scope = Object.freeze({ unit, operator, tx_id: id, digest: commitment("outputs", record),
    visibility: "withheld" });
  return { scope, record, signature };
}

async function verifiedTransfer(ledger, id) {
  const { scope, record, signature } = capture(ledger, id);
  check(await verifies(record.authority, signature, "outputs", record));
  const latest = capture(ledger, id);
  check(latest.scope.operator === scope.operator && latest.scope.digest === scope.digest &&
    latest.signature === signature);
  return { request: Object.freeze({ kind: "transfer", ...scope }), outputSignature: signature };
}

export async function recordingRequest(ledger, id) {
  return (await verifiedTransfer(ledger, id)).request;
}

// review reads the durable account decision through a trusted binding.
// approve is an independent unit-operator action, never an admin key.
// Only the operator proof can enter the existing recording format.
export async function reviewedVisibility(ledger, id, { review, approve }) {
  const { request, outputSignature } = await verifiedTransfer(ledger, id);
  const receipt = await review(request);
  check(graphId(receipt));
  const { kind, ...record } = request;
  Object.freeze(record);
  const current = () => {
    // The output digest covers the body, not its authority signature.
    // Keep the exact verified signature pinned across both callbacks.
    const { scope, signature } = capture(ledger, id);
    check(scope.digest === record.digest && scope.operator === record.operator && signature === outputSignature);
  };
  current();
  const signature = await approve(record, receipt);
  check(await verifies(record.operator, signature, "recording-visibility", record));
  check(await review(request) === receipt);
  current();
  return Object.freeze({ record, signature });
}
