// #32579. Only the private coordinator calls this while holding the
// participants' serial lanes. Each local journal and its replay marker
// share one transaction. Visibility stays closed until every durable ACK.
import { commitment } from "./signing.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "cycle-delivery-unavailable");
const key = "cycle:pending";

function apply(ledger, decision, { unit, tx_id, hash }) {
  const pending = ledger.load(key);
  check(pending?.id === decision.id && pending.hash === hash && Object.keys(pending).length === 3);
  if (Object.hasOwn(pending, "applied")) {
    // Crash after a local commit, before the coordinator saw its ACK.
    const saved = ledger.transaction(tx_id);
    check(pending.applied === tx_id && saved?.cycle === decision.id && saved.unit === unit &&
      saved.tx_id === tx_id && saved.submission_id === decision.submission_id);
    return;
  }
  const { write } = pending;
  check(write && commitment("cycle-write", write) === hash && write.previous === ledger.tip().tip);
  const { tx, proposal, accounts, holds } = write;
  check(tx.unit === unit && tx.tx_id === tx_id && tx.cycle === decision.id &&
    tx.submission_id === decision.submission_id && proposal.intent.submission_id === decision.submission_id);
  for (const [account, row] of accounts) ledger.save("account:" + account, row);
  for (const [hold, row] of holds) {
    ledger.save("hold:" + hold, row);
    ledger.save("cycle-hold:" + hold, new Map(write.origins ?? []).get(hold) ?? decision.contract);
  }
  for (const { object, hash, to } of tx.bundle.objects)
    ledger.save("bundle-owner:" + object, { object, hash, owner: to, provenance: tx_id, unit });
  ledger.writeJournal({ ...write, intent: proposal.intent, authenticated: true });
  ledger.save(key, { id: decision.id, hash, applied: tx_id });
}

export async function deliverCycle(decision, ledgers, decisions, afterApply) {
  const saved = decisions.decision(decision.id);
  check(saved && commitment("cycle-decision", saved) === commitment("cycle-decision", decision));
  for (const participant of saved.transactions) {
    const { unit, hash } = participant;
    if (decisions.applied(saved.id, unit)) continue;
    const ledger = ledgers.get(unit);
    check(ledger?.unit === unit && ledger.env.CYCLE === decisions);
    ledger.storage.transactionSync(() => apply(ledger, saved, participant));
    await afterApply?.(saved.id, unit);
    check(ledger.env.CYCLE === decisions);
    decisions.acknowledge(saved.id, unit, hash);
  }
  check(decisions.complete(saved.id));
}
