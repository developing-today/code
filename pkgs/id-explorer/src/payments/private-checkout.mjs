// #32542. Private trusted-wallet boundary only. No public routing,
// ambient fetch, payment credentials, guest RPC or provider callbacks.
import { readBoundedJson } from "../bounded-body.mjs";
import { validPersonID } from "../linked-ids.mjs";
import { graphId } from "./evidence.mjs";
import { ownerWallet } from "./owner-wallet.mjs";
import { scheduledPurchases } from "./purchase-alarm.mjs";
import { walletBalances } from "./wallet-balances.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "purchase-unavailable");
const reply = (body, status = 200) => Response.json(body, { status, headers: {
  "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer",
  "X-Content-Type-Options": "nosniff", "Cross-Origin-Resource-Policy": "same-origin",
} });

// Bind a direct signed-in principal to the *host's* verified wallet key.
// A publisher ID is not a payment key. A linked or selected identity,
// request field or provider reference cannot nominate a different key.
export async function privateCheckout(storage, options, { accounts, walletFor, origin, schedule, balanceToken, exchange }) {
  check(new URL(origin).origin === origin && origin.startsWith("https://") &&
    typeof accounts?.sessionInfo === "function" && typeof accounts.links?.identity === "function" &&
    typeof walletFor === "function");
  const host = await scheduledPurchases(storage, options, schedule);
  const { service } = host;
  const wallet = exchange && ownerWallet(storage, host, options, exchange);

  async function fetch(request) {
    try {
      check(request.method === "POST" && request.url === origin + "/private/purchases" &&
        request.headers.get("origin") === origin &&
        request.headers.get("content-type")?.split(";")[0] === "application/json");
      const session = await accounts.sessionInfo(request);
      check(validPersonID(session?.id) && session.id === session.root);
      const buyer = walletFor(session.id);
      const current = () => {
        const live = accounts.links.identity(session.sessionHash);
        return !request.signal.aborted && live?.id === session.id && live.root === session.root &&
          walletFor(session.id) === buyer;
      };
      check(publicKey(buyer) && current());
      const body = await readBoundedJson(request, 8192);
      check(Object.keys(body).length === 2 && Object.hasOwn(body, "action") &&
        Object.hasOwn(body, "input") && current());
      const { action, input } = body;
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
