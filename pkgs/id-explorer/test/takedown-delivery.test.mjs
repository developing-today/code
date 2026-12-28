// Oracle: a receiving home must retain the exact public notice once,
// independently attest the fresh delivery and leave its serving policy intact.
import assert from "node:assert/strict";
import test from "node:test";
import { request } from "playwright-core";
import { graphRecord, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { peerDeliveryPath } from "../src/takedown-delivery.mjs";
import { fixture, note, object, submit } from "./takedown-fixture.mjs";

const refused = { refused: true };
const headers = { "content-type": "application/json" };
async function decision(source, prior = null) {
  const { a, operator, send } = source;
  const filing = prior?.filing ?? (await send(a, "file", await submit(a, note(a, "T4")))).id;
  const signed = await submit(operator, { item: 0, filing, prior: prior?.id ?? null,
    state: prior ? "clear" : "suspended", rationale: "abusive-content", reason: "Private decision" },
  { operation: "decide-takedown" });
  return { filing, ...await send(operator, "decide", signed) };
}

test("workerd: private HTTPS exchange verifies retention, retry, channel loss and independent policy", async t => {
  const channel = crypto.randomUUID();
  const peer = await fixture(t, { channel });
  const transport = await request.newContext({ ignoreHTTPSErrors: true });
  t.after(() => transport.dispose());
  let sendMode, saved, requests = 0;
  const sent = [], statuses = [];
  async function post(data, patch = {}) {
    const url = await peer.endpoint();
    assert.match(url, /^https:\/\/127\.0\.0\.1:\d+$/);
    const res = await transport.post(url + peerDeliveryPath, {
      data, headers: { ...headers, "x-fixture-channel": channel, ...patch },
      maxRedirects: 0, timeout: 5000,
    });
    assert.equal(res.headers()["cache-control"], "no-store");
    statuses.push(res.status());
    return new Response(await res.body(), { status: res.status(), headers });
  }
  const source = await fixture(t, { outlet: async req => {
    requests++;
    assert.equal(req.method, "POST");
    assert.equal(req.url, "https://delivery.test" + peerDeliveryPath);
    assert.equal(req.headers.has("cookie"), false);
    const text = await req.text();
    sent.push(text);
    if (sendMode === "old") return new Response(saved, { headers });
    if (sendMode === "drop") return new Response(null, { status: 503 });
    if (sendMode === "bad-channel") return post(text, { "x-fixture-channel": "wrong" });
    if (sendMode === "alter") {
      const value = JSON.parse(text);
      value.packet.notice.action = "clear";
      return post(JSON.stringify(value));
    }
    const reply = await post(text);
    if (reply.ok) saved = await reply.clone().text();
    if (sendMode === "lost-reply") return new Response(null, { status: 503 });
    return reply;
  } });
  const { a, operator, send } = source;
  const first = await decision(source);
  const command = { home: peer.a.home, provenance: first.id };
  const deliver = (user = operator, data = command, interrupt) => send(user, "deliverPeerNotice", data, interrupt);
  const notices = () => peer.send(peer.operator, "peerNotices");
  assert.deepEqual(await deliver(), refused);
  await send(operator, "peer", peer.a.home);
  await peer.send(peer.operator, "peer", a.home);
  assert.deepEqual(await deliver(a), refused);
  assert.deepEqual(await deliver(operator, { ...command, origin: "https://other.test" }), refused);
  assert.deepEqual(await deliver(operator, { ...command, provenance: first.filing }), refused);
  assert.deepEqual(await deliver(operator, command, "demote"), refused);
  await send(operator, "demote", false);
  assert.equal(requests, 0);
  for (sendMode of ["bad-channel", "alter", "drop"]) assert.deepEqual(await deliver(), refused);
  assert.deepEqual(statuses, [403, 403]);
  assert.deepEqual(await notices(), []);
  sendMode = "lost-reply";
  assert.deepEqual(await deliver(), refused);
  assert.equal((await notices()).length, 1);
  sendMode = undefined;
  const result = await deliver();
  assert.equal(result.provenance, first.id);
  assert.equal(result.peer, peer.a.home);
  assert.equal(await verifyActionReceipt(result.receipt, peer.a.home), true);
  assert.equal(result.receipt.event.action, graphRecord({ schema: "id.takedown.retained/v1",
    peer: peer.a.home, id: result.id, nonce: result.nonce }).id);
  assert.equal(result.receipt.event.chain, result.id);
  assert.equal(result.receipt.event.classification, "private");
  assert.equal((await notices()).length, 1);
  for (const text of sent) for (const hidden of [operator.actor, a.actor, "Private decision", "target-account",
    "statement", "accuser", "evidence", first.filing]) assert.ok(!text.includes(hidden));
  sendMode = "old";
  assert.deepEqual(await deliver(), refused);
  for (const patch of [{ origin: "https://other.test" }, { cookie: "outer=1" }])
    assert.equal((await post(sent.at(-1), patch)).status, 403);
  assert.equal((await post("x".repeat(8193))).status, 403);
  sendMode = undefined;
  await peer.restart();
  assert.deepEqual(await notices(), []);
  assert.deepEqual(await deliver(), refused);
  await peer.send(peer.operator, "peer", a.home);
  assert.equal((await deliver()).id, result.id);
  const next = await decision(source, first);
  assert.ok((await deliver(operator, { ...command, provenance: next.id })).id);
  assert.deepEqual((await notices()).map(row => row.action), ["suspended", "clear"]);
  assert.deepEqual(await peer.send(peer.operator, "model"), { count: 0, freezes: 0 });
  assert.equal((await peer.send(peer.a, "inspect", { target: object.id })).eligible, true);
});
