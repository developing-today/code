// The authenticated catalog resolves the payment key. Neither the request
// nor a switched linked account can nominate a different wallet.
import { readBoundedJson } from "../bounded-body.mjs";
import { validPersonID } from "../linked-ids.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "wallet-unavailable");

export function walletReply(body, status = 200) {
  return Response.json(body, { status, headers: {
    "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer",
    "X-Content-Type-Options": "nosniff", "Cross-Origin-Resource-Policy": "same-origin",
  } });
}

export function walletRequests({ origin, accounts, walletFor }, path) {
  check(new URL(origin).origin === origin && origin.startsWith("https://") &&
    typeof accounts?.sessionInfo === "function" && typeof accounts.links?.identity === "function" &&
    typeof walletFor === "function");
  return async request => {
    check(request.method === "POST" && request.url === origin + path &&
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
    return { buyer, current, session: session.sessionHash, action: body.action, input: body.input };
  };
}
