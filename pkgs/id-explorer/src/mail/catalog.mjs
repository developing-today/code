// #32560. Only a private Worker with the catalog binding and the matching
// credential can submit an opaque retained receipt. No evidence crosses here.
import { AccountNotifications } from "../account-notifications.mjs";
import { readBoundedJson } from "../bounded-body.mjs";
import { graphRecord, stableId } from "../namespace-registry.mjs";
import { mailNotifications, mailSource } from "./account.mjs";

export const mailReceiptPath = "/internal/mail/receipt";
const address = "https://catalog.internal" + mailReceiptPath;
const headers = { "cache-control": "private, no-store" };
const refused = () => new Response(null, { status: 404, headers });
const configured = token => typeof token === "string" && /^[!-~]{32,512}$/.test(token);
const credential = "x-mail-receipt-token";
const encode = text => new TextEncoder().encode(text);

async function authorized(request, token) {
  const supplied = request.headers.get(credential);
  if (!configured(token) || !configured(supplied)) return false;
  // Workers compares equal-size digests in native constant time.
  const hash = value => crypto.subtle.digest("SHA-256", encode(value));
  return crypto.subtle.timingSafeEqual(await hash(token), await hash(supplied));
}

function valid(row) {
  return row && typeof row === "object" && !Array.isArray(row) &&
    Object.keys(row).length === 5 && ["source", "kind", "classification", "ref", "at"].every(k => Object.hasOwn(row, k)) &&
    row.source === "retained-delivery" && row.kind === "dmca-email" && row.classification === "private" &&
    typeof row.ref === "string" && stableId.test(row.ref) && Number.isSafeInteger(row.at) && row.at >= 0;
}

// Construct once. Disabled hosts and unrelated Durable Objects create no
// inbox tables. Reading notifications remains a separate authenticated path.
export function catalogMail(state, env, accounts) {
  let notify;
  return async request => {
    try {
      if (request.url !== address || request.method !== "POST" ||
          request.headers.get("content-type") !== "application/json" ||
          ["cookie", "origin", "authorization", "content-encoding"].some(name => request.headers.has(name)) ||
          !configured(env.MAIL_RECEIPT_TOKEN) || !state.id.equals(env.STORE.idFromName("catalog")) ||
          !await authorized(request, env.MAIL_RECEIPT_TOKEN)) return refused();
      const receipt = await readBoundedJson(request, 512);
      if (request.signal.aborted || !valid(receipt) || receipt.at > Date.now()) return refused();
      if (!notify) {
        const notifications = new AccountNotifications(accounts, { notificationSource: mailSource(accounts) });
        notify = mailNotifications({ accounts, notifications });
      }
      return Response.json({ id: notify(receipt) }, { headers });
    } catch {
      return refused();
    }
  };
}

// Only acknowledge an exact match for the expected private event. The
// importer's transactional outbox can retry any refusal or ambiguous reply.
export async function deliverReceipt(env, receipt, signal) {
  try {
    if (configured(env.MAIL_RECEIPT_TOKEN) && valid(receipt)) {
      const catalog = env.CATALOG.get(env.CATALOG.idFromName("catalog"));
      const { ref, kind, at, classification, source } = receipt;
      const reply = await catalog.fetch(new Request(address, {
        method: "POST", redirect: "manual", signal,
        headers: { "content-type": "application/json", [credential]: env.MAIL_RECEIPT_TOKEN },
        body: JSON.stringify({ ref, kind, at, classification, source }),
      }));
      if (reply.status === 200 && !reply.redirected) {
        const ack = await readBoundedJson(reply, 256);
        if (ack && Object.keys(ack).length === 1 &&
            ack.id === graphRecord({ schema: "id.account.notice/v1", ref, kind }).id) return ack.id;
      }
    }
  } catch { /* Never propagate transport details or message data. */ }
  throw Error("Mail receipt unconfirmed");
}
