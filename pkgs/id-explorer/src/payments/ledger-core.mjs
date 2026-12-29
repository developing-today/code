import { identifier, LedgerError, requireLedger } from "./stage.mjs";

// Internal API (#32536). Only trusted authority code receives this handle.
// submit proposes one ordered batch and returns its final authorization and
// settlement result. There is no separate pending external rail at rollout.
export class LedgerCore {
  constructor(unit, request) {
    requireLedger(identifier(unit), "bad-unit");
    this.unit = unit;
    this.request = request;
  }

  submit(proposal) { return this.request("submit", proposal); }
  account(id) { return this.request("account", id); }
  hold(id) { return this.request("hold", id); }
  transaction(id) { return this.request("transaction", id); }
  statement(account, after = 0, limit = 25) { return this.request("statement", { account, after, limit }); }
  queue(account, after = 0, limit = 25) { return this.request("queue", { account, after, limit }); }
  pendingReceipt(account, tx_id) { return this.request("pending-receipt", { account, tx_id }); }
  escalations(account, after = 0, limit = 25) { return this.request("escalations", { account, after, limit }); }
  escalate(proof) { return this.request("escalate", proof); }
  verify(id) { return this.request("verify", id); }
  after(proof) { return this.request("after", proof); }
  contest(proof) { return this.request("contest", proof); }
  appeal(proof) { return this.request("appeal", proof); }
  log(after = 0, limit = 25) { return this.request("log", { after, limit }); }
  checkpoint() { return this.request("checkpoint", null); }
}

export function cloudflareLedger(env, unit) {
  const object = env.LEDGER.get(env.LEDGER.idFromName(unit));
  return new LedgerCore(unit, async (op, value) => {
    const response = await object.fetch("https://ledger.internal/", {
      method: "POST", body: JSON.stringify({ unit, op, value }),
    });
    if (response.status === 400) throw new LedgerError("bad-request");
    if (!response.ok) throw Error("Ledger request failed (" + response.status + ")");
    return response.json();
  });
}
