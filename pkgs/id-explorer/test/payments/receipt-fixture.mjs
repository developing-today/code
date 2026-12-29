// Isolated ID account and signed currency. No external purchase calls.
import assert from "node:assert/strict";
import { CurrencyLedger } from "../../src/payments/currency-ledger.mjs";
import { privateReceipts } from "../../src/payments/private-receipts.mjs";
import { sign } from "../../src/payments/signing.mjs";
import { checkoutFixture, origin } from "./checkout-fixture.mjs";
import { proposal, signer } from "./conformance.mjs";

export const path = "/private/receipts";
export async function receiptFixture(t) {
  const f = await checkoutFixture(t);
  const { owner, buyer, publisher, cookie, accounts, state, currency, env, authority } = f;
  const { unit } = currency, account = buyer.id, seller = await signer();
  const policy = { ...env.LEDGER_UNITS[unit], receipt_ms: 1, world_owners: [seller.id] };
  env.LEDGER_UNITS[unit] = policy;
  // The registered ledger was opened during checkout setup. Recreate its
  // actor over the same SQLite storage to pick up the test review policy.
  f.actors.set(unit, new CurrencyLedger(f.actors.get(unit).ctx, env));
  const direct = p => ({ mode: "direct", principal: p.id, signer: p.id });
  const proposals = new Map();
  async function submit(nonce, op, keys, expected = "settled") {
    const request = await proposal(unit, nonce, [op], keys);
    const tx = await currency.submit(request);
    assert.equal(tx.status, expected, tx.reason);
    proposals.set(tx.tx_id, request);
    return tx.tx_id;
  }
  const issue = await submit("fund", { kind: "issuance", actor: direct(owner), from: "issuance",
    to: account, amount: "99" }, [owner]);
  const pay = (nonce, amount = "3", expected) => submit(nonce, { kind: "transfer",
    from: account, to: seller.id, amount, actor: direct(buyer) }, [buyer, seller], expected);
  const first = await pay("first"), second = await pay("second");
  state.blocked = new Set();
  state.choices = ["site", "world", "both"];
  const wallet = { accounts, origin, walletFor: id => id === publisher && state.wallet,
    ledger: currency, operator: owner.id, authority: authority.id,
    allowed: (key, currency, id) => key === account && currency === unit && !state.blocked.has(id) };
  const route = privateReceipts({ ...wallet, audiences: () => state.choices,
    resolveName: async name => {
      const { binding } = await f.resolve(name);
      await state.check?.();
      return state.corrupt ? { ...binding, ledgerCheckpoint: false } : binding;
    },
    readBlob: async id => (await f.object(id)).bytes });
  function call(action, input, headers, request = route, url = path) {
    return request.fetch(new Request(origin + url, { method: "POST", headers: { origin, cookie,
      "content-type": "application/json", ...headers }, body: JSON.stringify({ action, input }) }));
  }
  async function load(tx_id) {
    return { policy, verification: await currency.verify(tx_id), proposal: proposals.get(tx_id) };
  }
  const proof = async record => ({ record, signature: await sign(buyer.key, "escalate", record) });
  return { ...f, account, unit, seller, issue, first, second, submit, pay, wallet, route, call, load, proof };
}
