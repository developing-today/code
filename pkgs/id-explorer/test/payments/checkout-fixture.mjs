import { PublisherAccounts } from "../../src/identity.mjs";
import { privateCheckout } from "../../src/payments/private-checkout.mjs";
import { paymentTokenHash } from "../../src/payments/authority.mjs";
import { ExchangeDecision } from "../../src/payments/exchange-decision.mjs";
import { verifyPublicPayment } from "../../src/payments/public-verification.mjs";
import { hex, sign, verifies } from "../../src/payments/signing.mjs";
import { signer } from "./conformance.mjs";
import { purchaseFixture } from "./purchase-fixture.mjs";

export const origin = "https://example.test";
export const endpoint = origin + "/private/purchases";

export async function checkoutFixture(t, { exchangeWindow, passkey = false, interval = 10_000 } = {}) {
  const f = await purchaseFixture(t, { windows: exchangeWindow === undefined ? {} : { steam: exchangeWindow } });
  const { journal, buyer, state, catalog, policy, env } = f;
  const library = await signer(), credentials = new Map(), grants = new Map();
  env.PAYMENT_CALLERS = {};
  for (const unit of [policy.currency, policy.provisional]) {
    env.LEDGER_UNITS[unit] = Object.freeze({ ...env.LEDGER_UNITS[unit], library: library.id });
    const value = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
    const expires = Date.now() + 300_000;
    const grant = { unit, parent: null, issuer: buyer.id, delegate: library.id, path: ["payments"],
      kinds: ["account"], id: "balance-" + unit, depth: 0, valid_until: expires };
    const chain = [{ grant, signature: await sign(buyer.key, "grant", grant) }];
    const caller = { unit, account: buyer.id, scopes: ["account"], chain, role: "library", revoked: false, expires };
    env.PAYMENT_CALLERS[await paymentTokenHash(value)] = caller;
    credentials.set(unit, value);
    grants.set(unit, caller);
  }
  let alarm = null;
  journal.getAlarm = async () => alarm;
  journal.setAlarm = async time => { alarm = time; };
  const accounts = new PublisherAccounts(catalog);
  const publisher = "u-" + "1".repeat(64);
  const token = hex(crypto.getRandomValues(new Uint8Array(32)));
  const cookie = "__Host-launchpad=" + token;
  const session = await accounts.session(new Request(origin, { headers: { cookie } }));
  if (!passkey) catalog.sql.exec("INSERT INTO web_sessions VALUES(?,?,?)", session, publisher, Date.now() + 300_000);
  state.wallet = buyer.id;
  const coordinator = await signer();
  async function open() {
    const options = f.hostOptions();
    let exchange;
    if (exchangeWindow !== undefined) {
      const decisions = new ExchangeDecision(journal, { authority: coordinator.id,
        sign: (domain, body) => sign(coordinator.key, domain, body),
        unitAuthority: unit => f.actors.has(unit) ? f.authority.id : null });
      env.EXCHANGE = { authority: coordinator.id, decisions };
      exchange = { ledger: unit => f.actors.get(unit), lifetime: 30_000,
        async approve(record, signature) {
          if (!await verifies(buyer.id, signature, "currency-exchange", record)) throw Error("invalid approval");
          state.approvals = (state.approvals ?? 0) + 1;
          await state.beforeOwner?.();
          return sign(f.owner.key, "currency-exchange", record);
        } };
      // Independent counter-leg evidence for the purchase host. The
      // full signed decision verifier also runs where installed.
      options.exchange = async ({ leg, tx_id, recording }) => {
        const id = leg.exchange_id, decision = decisions.decision(id);
        const receipt = side => "exchange:fx-" + side + "-" + id.slice(-64);
        const take = f.actors.get(policy.provisional).load(receipt("take"));
        const give = f.actors.get(policy.currency).load(receipt("give"));
        if (!decisions.complete(id) || decision.record.action !== "release" || take.completed !== tx_id ||
            (await f.ledger.verify(tx_id)).recording !== recording || give.to !== leg.from ||
            give.amount !== leg.amount || give.action !== "release" || give.decision.signature !== decision.signature ||
            !await verifies(coordinator.id, decision.signature, "exchange-decision", decision.record)) return false;
        const report = await verifyPublicPayment({ operator: policy.owner, unit: policy.currency, tx_id: give.completed,
          lookup: (_, tx) => f.currency.verify(tx), readBlob: async ref => (await f.object(ref)).bytes,
          resolveName: async name => (await f.resolve(name)).binding });
        return report.verified;
      };
    }
    const host = await privateCheckout(journal, options, { origin, accounts, exchange,
      walletFor: id => id === (passkey ? state.registered : publisher) && state.wallet,
      balanceToken: ({ account, unit }) => buyer.id === account && credentials.get(unit),
      schedule: { since: "2026-01-01T00:00:00Z", interval } });
    env.PROVISIONAL_UNITS[policy.provisional] = host.projection;
    return host;
  }
  const offer = { sku: "pack", idempotency_key: "checkout", valid_until: Date.now() + 180_000 };
  return { ...f, grants, publisher, token, session, cookie, accounts, open, offer, due: () => alarm };
}
