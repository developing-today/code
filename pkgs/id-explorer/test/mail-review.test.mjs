import assert from "node:assert/strict";
import test from "node:test";
import { fixture, proof } from "./takedown-fixture.mjs";
import { origin } from "./launchpad-fixture.mjs";

async function review(t, mailReview = true) {
  const kit = await fixture(t, { accountHost: true, sharedReview: true, mail: true, mailReview });
  const { operator, send, accountRequest } = kit;
  const ref = proof(82);
  const { id } = await send(operator, "mail-deliver", {
    source: "retained-delivery", ref, kind: "dmca-email", classification: "private", at: Date.now() - 1000,
  });
  assert.ok(id);
  const read = (op, value, user = operator, site = origin) =>
    accountRequest(user, site + "/private/takedowns", {
      method: "POST", headers: { origin: site, "content-type": "application/json" },
      body: JSON.stringify({ actor: user.actor, op, value }),
    });
  return { ...kit, ref, id, read, mode: name => send(operator, "mail-mode", name) };
}

async function denied(response) {
  assert.equal(response.status, 403);
  assert.equal(response.headers.get("cache-control"), "private, no-store");
  assert.deepEqual(await response.json(), { refused: true });
}

test("workerd: a live priority card opens private mail and numbered evidence from both apps", async t => {
  // Oracle: exact RPC trace, allowlisted summary and original synthetic bytes.
  const { operator, login, id, read, ref, send } = await review(t);
  const pm = "https://pm.test", reviewer = await login(operator.keys, pm);
  const info = await read("mail-summary", { id }, reviewer, pm);
  assert.equal(info.status, 200);
  assert.equal(info.headers.get("cache-control"), "private, no-store");
  assert.deepEqual(await info.json(), { bytes: 2, parts: 1, extraction: "complete", ambiguous: false });
  assert.deepEqual(await send(operator, "mail-calls"),
    ["dmca@developing.today", "dmca@developing-today.com"].map(address =>
      ({ address, actor: operator.actor, ref, part: "summary" })));
  for (const [part, bytes] of [[null, [41, 42]], [0, [82]]]) {
    const file = await read("mail-file", { id, part });
    assert.equal(file.status, 200);
    assert.equal(file.headers.get("content-type"), "application/octet-stream");
    assert.equal(file.headers.get("content-disposition"), "attachment");
    assert.equal(file.headers.get("x-content-type-options"), "nosniff");
    assert.equal(file.headers.get("cache-control"), "private, no-store");
    assert.equal(file.headers.has("x-sender"), false);
    assert.deepEqual([...new Uint8Array(await file.arrayBuffer())], bytes);
  }
});

test("workerd: mail cannot be addressed by a client or reached through a stale receipt", async t => {
  // Oracle: no unauthorized RPC, and identical opaque refusals for access loss,
  // missing evidence and a mailbox returning an unexpected projection.
  const { id, ref, a, read, mode, send, operator } = await review(t);
  await denied(await read("mail-summary", { id }, a));
  await denied(await read("mail-summary", { id, ref }));
  await denied(await read("mail-summary", { id: ref }));
  for (const part of [-1, "summary", 32, 0.5, undefined]) await denied(await read("mail-file", { id, part }));
  await denied(await read("mail-file", { id, part: 0, address: "other" }));
  await send(operator, "restrict", true);
  await denied(await read("mail-summary", { id }));
  await send(operator, "restrict", false);
  await send(operator, "revoke", ref);
  await denied(await read("mail-file", { id, part: null }));
  await send(operator, "revoke", null);
  await mode("deny");
  await denied(await read("mail-summary", { id }));
  assert.deepEqual(await send(operator, "mail-calls"), []);
  for (const name of ["missing", "extra", "withdraw"]) {
    await mode(name);
    await denied(await read("mail-summary", { id }));
  }
  await mode("active");
  await denied(await read("mail-file", { id, part: 0 }));
  await mode("normal");
  await denied(await read("mail-file", { id, part: 1 }));
});

test("workerd: a receipt alone cannot activate mail access", async t => {
  // Oracle: a configured catalog with no mailbox binding serves no bytes.
  const { id, read } = await review(t, false);
  await denied(await read("mail-summary", { id }));
  await denied(await read("mail-file", { id, part: null }));
});

test("workerd: withdrawal and sign-out stop evidence in flight", async t => {
  // Oracle: only block one escapes on either side of the second read.
  const { send, operator, id } = await review(t);
  const probe = fault => send(operator, "probe-mail", { id, part: null }, fault);
  assert.deepEqual(await probe("cancel"), { first: 41, cancelled: true });
  assert.deepEqual(await probe("interrupt"), { first: 41, blocked: true });
  assert.deepEqual(await probe("demote"), { first: 41, blocked: true });
  await send(operator, "demote", false);
  assert.deepEqual(await probe("logout"), { first: 41, blocked: true });
});
