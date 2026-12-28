import { PublisherAccounts } from "../../src/identity.mjs";
import { privateCheckout } from "../../src/payments/private-checkout.mjs";
import { paymentTokenHash } from "../../src/payments/authority.mjs";
import { hex, sign } from "../../src/payments/signing.mjs";
import { signer } from "./conformance.mjs";
import { purchaseFixture } from "./purchase-fixture.mjs";

export const origin = "https://example.test";
export const endpoint = origin + "/private/purchases";

export async function checkoutFixture(t) {
  const f = await purchaseFixture(t);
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
  catalog.sql.exec("INSERT INTO web_sessions VALUES(?,?,?)", session, publisher, Date.now() + 300_000);
  state.wallet = buyer.id;
  async function open() {
    const host = await privateCheckout(journal, f.hostOptions(), { origin, accounts,
      walletFor: id => id === publisher && state.wallet,
      balanceToken: ({ account, unit }) => buyer.id === account && credentials.get(unit),
      schedule: { since: "2026-01-01T00:00:00Z", interval: 10_000 } });
    env.PROVISIONAL_UNITS[policy.provisional] = host.projection;
    return host;
  }
  const offer = { sku: "pack", idempotency_key: "checkout", valid_until: Date.now() + 180_000 };
  return { ...f, grants, publisher, token, session, cookie, accounts, open, offer, due: () => alarm };
}
