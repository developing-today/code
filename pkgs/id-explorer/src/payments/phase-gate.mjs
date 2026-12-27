// #32569. Only a new discretionary phase is gated. A release in the
// original signed batch, automatic expiry, and refunds are not new user
// confirmations. The exchange and marketplace have their own decisions.
import { verification } from "./evidence.mjs";
import { commitment, verifies } from "./signing.mjs";
import { requireLedger } from "./stage.mjs";

const slot = id => "escrow-phase:" + id;
const check = ok => requireLedger(ok, "missing-phase-confirmation");

function priorPhase(ledger, id) {
  const pointer = ledger.load(slot(id));
  if (pointer) return pointer;
  // Existing open holds predate this projection. Replay the latest
  // settled hold or partial release, never an unsuccessful attempt.
  return ledger.read(`SELECT id FROM ledger_tx t WHERE json_extract(t.data,'$.status')='settled'
    AND EXISTS (SELECT 1 FROM json_each(t.data,'$.ops') op WHERE json_extract(op.value,'$.hold_id')=?
      AND json_extract(op.value,'$.kind') IN ('hold','release')) ORDER BY t.rowid DESC LIMIT 1`, id)?.id;
}

export async function escrowPhases(ledger, intent, at) {
  const phases = [], seen = new Set();
  for (const op of intent.ops) {
    const { hold_id: id, kind } = op;
    if (kind !== "release" || op.order_id || seen.has(id)) continue;
    const hold = ledger.hold(id);
    if (!hold || hold.custodian !== "escrow" || at >= hold.expires) continue;
    seen.add(id);
    const previous = priorPhase(ledger, id);
    check(previous);
    const proof = verification(ledger, previous, at);
    const party = proof?.receipts.find(p => p.account === op.from);
    const event = party?.evidence;
    check(proof?.policy.class === "B" && !party?.contested && !proof.reversed_by && event);
    const { record, signature } = event.record.detail;
    check(event.record.tx_id === previous && event.record.state === "after" &&
      event.record.authority === ledger.policy.authority && event.record.unit === ledger.unit &&
      event.hash === commitment("entry", { record: event.record, signature: event.signature }) &&
      record.unit === ledger.unit && record.tx_id === previous && record.account === op.from &&
      record.digest === proof.digest && record.next_intent === commitment("intent", intent) &&
      event.record.at < record.valid_until && event.record.at <= at &&
      await verifies(ledger.policy.authority, event.signature, "event", event.record) &&
      await verifies(op.from, signature, "after", record));
    phases.push({ hold_id: id, previous, after: event.hash });
  }
  return phases;
}

export function advanceEscrow(ledger, staged, tx_id) {
  for (const [id, hold] of staged.holds)
    if (hold.custodian === "escrow" && !hold.order_id && hold.state === "open")
      ledger.save(slot(id), tx_id);
}
