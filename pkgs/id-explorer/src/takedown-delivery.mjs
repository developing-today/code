// Private, operator-triggered delivery of one existing public notice.
// The recipient verifies the same graph envelope used for offline exchange.
// The reply proves retention at this home only. It grants no enforcement.
import { readBoundedJson } from "./bounded-body.mjs";
import { graphRecord, verifyActionReceipt } from "./namespace-registry.mjs";
import { issuePeerNotice, retainPeerNotice } from "./takedown-peers.mjs";

export const peerDeliveryPath = "/private/takedowns/notices";
const headers = { "content-type": "application/json", "cache-control": "no-store" };
const isHome = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const uuid = value => typeof value === "string" &&
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);
const commitment = (peer, id, nonce) =>
  graphRecord({ schema: "id.takedown.retained/v1", peer, id, nonce }).id;

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export async function deliverPeerNotice(authority, trust, peer, provenance, signal, authorize) {
  try {
    const actor = authorize();
    check(isHome(peer) && trust.takedownPeer?.(peer) === true && !signal.aborted);
    const channel = trust.peerChannel?.(peer, actor);
    const origin = channel?.origin;
    check(typeof origin === "string" && new URL(origin).protocol === "https:" && new URL(origin).origin === origin);
    const active = () => check(!signal.aborted && authorize() === actor && trust.takedownPeer(peer) === true &&
      channel.current() === true);
    const packet = await issuePeerNotice(authority, trust, provenance, active);
    check(packet.notice.home !== peer);
    const nonce = crypto.randomUUID(), id = graphRecord(packet.notice).id;
    const url = origin + peerDeliveryPath;
    const stop = AbortSignal.any([signal, AbortSignal.timeout(15_000)]);
    active();
    const response = await channel.dispatch(new Request(url, {
      method: "POST", headers, credentials: "omit", cache: "no-store", referrerPolicy: "no-referrer",
      redirect: "manual", signal: stop, body: JSON.stringify({ peer, nonce, packet }),
    }));
    active();
    check(!stop.aborted && response.status === 200 && !response.redirected && (!response.url || response.url === url) &&
      response.headers.get("content-type") === "application/json");
    const receipt = await readBoundedJson(response, 4096);
    const stamp = receipt.event;
    check(stamp.key === peer && stamp.action === commitment(peer, id, nonce) && stamp.chain === id &&
      stamp.member === null && stamp.classification === "private" && stamp.underDispute === undefined &&
      await verifyActionReceipt(receipt, peer));
    active();
    check(!stop.aborted);
    return { peer, provenance, id, nonce, receipt };
  } catch { throw Error("takedown-intake-refused"); }
}

export async function receivePeerDelivery(authority, trust, request) {
  try {
    const url = new URL(request.url);
    check(url.protocol === "https:" && url.pathname === peerDeliveryPath && !url.search &&
      request.method === "POST" && request.headers.get("content-type") === "application/json" &&
      !request.headers.has("cookie") && !request.headers.has("origin"));
    const session = await trust.peerSession(request);
    const source = session.home;
    const current = () => !request.signal.aborted && session.home === source && session.current() === true &&
      trust.takedownPeer?.(source) === true;
    check(isHome(source) && current());
    const body = await readBoundedJson(request, 8192);
    check(Object.keys(body).join() === "peer,nonce,packet");
    const { peer, nonce, packet } = body;
    check(isHome(peer) && uuid(nonce) && packet.notice.home === source && current() &&
      authority.sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home === peer);
    const { id } = await retainPeerNotice(authority, trust, packet, current);
    check(current());
    const receipt = await authority.attestAction(commitment(peer, id, nonce), id, null, "private", peer, Date.now());
    check(current() && receipt.event.home === peer);
    return new Response(JSON.stringify(receipt), { headers });
  } catch {
    return new Response(null, { status: 403, headers });
  }
}
