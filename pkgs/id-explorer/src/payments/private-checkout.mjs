// #32542. Private trusted-wallet boundary only. No public routing,
// ambient fetch, payment credentials, guest RPC or provider callbacks.
import { walletReply as reply, walletRequests } from "./private-wallet.mjs";
import { graphId } from "./evidence.mjs";
import { ownerWallet } from "./owner-wallet.mjs";
import { scheduledPurchases } from "./purchase-alarm.mjs";
import { walletBalances } from "./wallet-balances.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "purchase-unavailable");

export async function privateCheckout(storage, options, { accounts, walletFor, origin, schedule, balanceToken, exchange }) {
  const authenticate = walletRequests({ origin, accounts, walletFor }, "/private/purchases");
  const host = await scheduledPurchases(storage, options, schedule);
  const { service } = host;
  const wallet = exchange && ownerWallet(storage, host, options, exchange);

  async function fetch(request) {
    try {
      const { buyer, current, action, input } = await authenticate(request);
      let result;
      if (action === "exchange-review") {
        check(wallet && graphId(input));
        result = await wallet.review(input, buyer, current);
      } else if (action === "exchange-accept") {
        check(wallet);
        result = await wallet.accept(input, buyer, current);
      } else if (action === "balances") {
        check(input === buyer);
        result = await walletBalances(options, { buyer, current, token: balanceToken });
      } else if (action === "quote") {
        check(input?.buyer === buyer);
        result = service.quote(input);
      } else if (action === "start") {
        check(input?.record?.buyer === buyer);
        result = await service.start(input, current);
        if (result.url) check(service.destination(result.purchase_id, buyer) === result.url);
      } else {
        check(graphId(input));
        switch (action) {
          case "review": result = await service.review(input, buyer); break;
          case "status": result = service.status(input, buyer); break;
          case "destination": result = service.destination(input, buyer); break;
          case "returned": result = await service.returned(input, buyer, current); break;
          default: check(false);
        }
      }
      check(current());
      return reply(result);
    } catch {
      return reply({ error: "purchase-unavailable" }, 403);
    }
  }

  async function alarm() {
    try { return await host.alarm(); }
    finally { await wallet?.recover(); }
  }
  return Object.freeze({ fetch, alarm, projection: host.projection, history: host.history });
}
