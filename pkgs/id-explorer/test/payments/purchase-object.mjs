// Test-only workerd binding. The publisher transport is an in-process
// double. No ledger command, key access or external call is permitted.
import { PublisherAccounts } from "../../src/identity.mjs";
import { CurrencyRegistry } from "../../src/payments/currency-registry.mjs";
import { privateCheckout } from "../../src/payments/private-checkout.mjs";
import { verifyProvisionalPolicy } from "../../src/payments/provisional-policy.mjs";
import { unitSettings } from "../../src/payments/registered-unit.mjs";
import { createSteamMethod } from "../../src/payments/steam-method.mjs";

export class Checkout {
  constructor(ctx, env) {
    this.storage = ctx.storage;
    ctx.blockConcurrencyWhile(async () => {
      this.host = await this.open(env.FIXTURE);
    });
  }

  sql(query, ...args) { return this.storage.sql.exec(query, ...args).toArray()[0]; }

  async open({ pin, signed, units, buyer, cookie }) {
    const storage = this.storage;
    this.sql("CREATE TABLE IF NOT EXISTS counts(id INTEGER PRIMARY KEY,queries INTEGER,alarms INTEGER,unexpected INTEGER)");
    this.sql("INSERT OR IGNORE INTO counts VALUES(1,0,0,0)");
    const unexpected = () => {
      this.sql("UPDATE counts SET unexpected=unexpected+1");
      throw Error("unexpected payment operation");
    };
    const policy = await verifyProvisionalPolicy(signed, pin);
    const registry = new CurrencyRegistry(storage, { namespace: pin.namespace, operator: pin.owner,
      platform: pin.currency, treasury: () => null });
    const settings = {};
    for (const input of units) {
      const { unit } = await registry.register(input);
      settings[unit] = unitSettings(registry, unit, { authority: pin.owner, operator_capability: "admin" });
    }
    const env = { CURRENCY_REGISTRY: registry, LEDGER_UNITS: settings,
      LEDGER: { idFromName: name => name, get: () => ({ fetch: unexpected }) } };
    const accounts = new PublisherAccounts(storage);
    const publisher = "u-" + buyer, origin = "https://purchase.test";
    const session = await accounts.session(new Request(origin, { headers: { cookie } }));
    this.sql("INSERT OR IGNORE INTO web_sessions VALUES(?,?,?)", session, publisher, Date.now() + 120_000);
    const product = { amount: "12", price: "99", currency: "USD", minor_units: 2, itemId: 7, description: "Test" };
    const steamId = "76561198000001123", transid = "18446744073709551598";
    const steam = createSteamMethod({ storage, appId: 212, publisherKey: "a".repeat(32),
      returnUrl: origin + "/purchases", catalog: () => product,
      buyer: id => id === buyer && { steamId, ip: "192.0.2.43" },
      fetch: async (url, init) => {
        const target = new URL(url);
        const orderid = new URLSearchParams(init.body ?? target.search).get("orderid");
        const ok = params => Response.json({ response: { result: "OK", params } });
        switch (target.pathname.split("/")[2]) {
          case "GetUserInfo": return ok({ currency: "USD", status: "Active" });
          case "InitTxn": return ok({ orderid, transid, steamurl: "https://store.steampowered.com/test/" });
          case "GetReport": return ok({ count: 0, orders: [] });
          case "QueryTxn": {
            const { queries } = this.sql("UPDATE counts SET queries=queries+1 RETURNING queries");
            const status = queries === 1 ? "Approved" : "Failed";
            return ok({ orderid, transid, steamid: steamId, currency: "USD", status,
              items: [{ itemid: product.itemId, qty: 1, amount: 99, vat: 0, itemstatus: status }] });
          }
          default: return unexpected();
        }
      } });
    return privateCheckout(storage, { env, policy, methods: { steam }, catalog: () => product, sign: unexpected },
      { accounts, walletFor: id => id === publisher && buyer, origin,
        schedule: { since: "2026-01-01T00:00:00Z", interval: 250, limit: 2 } });
  }

  async fetch(request) {
    if (request.url === "https://purchase.test/counts") {
      const row = this.sql("SELECT queries,alarms,unexpected FROM counts");
      return Response.json({ ...row, state: this.sql("SELECT state FROM hosted_purchases")?.state });
    }
    return this.host.fetch(request);
  }

  async alarm() {
    this.sql("UPDATE counts SET alarms=alarms+1");
    await this.host.alarm();
  }
}

export default {
  fetch(request, env) {
    return env.CHECKOUT.get(env.CHECKOUT.idFromName("fixture")).fetch(request);
  },
};
