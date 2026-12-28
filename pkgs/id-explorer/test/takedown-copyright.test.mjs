// Oracle: independent Ed25519 verification, the existing claim gate,
// and exact separation between operator, public and contact projections.
import assert from "node:assert/strict";
import test from "node:test";
import { signControl, verifyControl } from "../src/namespace-control-signatures.mjs";
import { formPacket } from "../src/takedown-form.mjs";
import { fixture, proof, submit } from "./takedown-fixture.mjs";

const rejected = { refused: true };
const contact = { realName: "Example Creator", address: "1 Example Studio\nSample City" };

function packet(actor, path, changes = {}) {
  const fields = new FormData();
  const values = { type: "T2", track: "official", scope: "object", target: proof(5), reason: "misattribution",
    kind: "first-publish", evidence: proof(2), ownership: proof(70), ...contact, ...changes };
  for (const [name, value] of Object.entries(values)) if (value !== null) fields.append(name, value);
  return formPacket(path, fields, {
    principal: () => ({ actor: actor.actor, namespace: actor.id, era: actor.era }),
    sign: event => signControl(actor.keys.privateKey, event),
    resolveClaim: (who, id) => {
      assert.equal(who, actor.actor);
      assert.equal(id, proof(71));
      return { scope: "name", id: proof(8), namespace: actor.id };
    },
  });
}

test("workerd: both form paths use the same private official claim and isolate audited contact reads", async t => {
  const { a, b, operator, form, send, restart } = await fixture(t);
  const official = await form(a, "/dmca"), general = await form(a, "/takedown");
  for (const html of [official, general]) {
    assert.match(html, /<form method="dialog"/);
    assert.match(html, /<button disabled>/);
    for (const key of ["realName", "address", "ownership"])
      assert.match(html, new RegExp('name="' + key + '"[^>]*required'));
    assert.equal(html.includes(contact.realName), false);
  }
  assert.equal(general.split("<legend>Official DMCA claim")[1], official.split("<legend>Official DMCA claim")[1]);
  const exact = await packet(a, "/dmca");
  assert.ok(await verifyControl(a.keys.publicKey, exact.signed));
  assert.equal(JSON.stringify(exact.signed).includes(contact.address), false);
  const first = await form(a, "/dmca", exact);
  assert.deepEqual(Object.keys(first), ["id"]);
  assert.deepEqual(await form(a, "/dmca", exact), first);
  const indirect = await packet(a, "/takedown", { target: "", claim: proof(71) });
  assert.equal(indirect.signed.event.data.targets[0].scope, "name");
  assert.ok((await form(a, "/takedown", indirect)).id);
  await restart();
  const [summary] = await send(operator, "queue");
  const reports = await send(operator, "reports", summary);
  assert.equal(reports.reports.length, 2);
  assert.equal(reports.reports[0].review.rights[0].claimClass, "standard");
  assert.deepEqual(await send(b, "contact", first), rejected);
  await send(operator, "no-rights", true);
  assert.deepEqual(await send(operator, "contact", first), rejected);
  await send(operator, "no-rights", false);
  await send(operator, "restrict", true);
  assert.deepEqual(await send(operator, "contact", first), rejected);
  await send(operator, "restrict", false);
  assert.deepEqual(await send(operator, "contact", first), contact);
  assert.deepEqual(await send(operator, "contact-counts"), { contacts: 2, reads: 1 });
  const action = await submit(operator, { filing: first.id, item: 0, state: "suspended", prior: null,
    reason: "reviewed", rationale: "misattribution" }, { operation: "grant-takedown" });
  assert.ok((await send(operator, "decide", action)).id);
  const visible = JSON.stringify({ summary, reports, log: await send(null, "log") });
  for (const text of [contact.realName, "Example Studio", "Sample City"]) assert.equal(visible.includes(text), false);
});

test("workerd: ordinary copyright and official claims stay separate, missing or stale proof fails closed", async t => {
  const { a, b, operator, send, form } = await fixture(t);
  const regular = await packet(a, "/takedown", { track: "regular", realName: null, address: null, ownership: null });
  assert.deepEqual(await form(a, "/dmca", regular), rejected);
  assert.ok((await form(a, "/takedown", regular)).id);
  for (const changes of [{ address: " " }, { realName: "" }, { ownership: "" }, { claim: proof(70) }])
    await assert.rejects(packet(a, "/dmca", changes));
  const original = await packet(a, "/dmca");
  for (const user of [null, b]) assert.deepEqual(await form(user, "/dmca", original), rejected);
  for (const changes of [{ realName: "" }, { address: "swapped" }, { admin: true }])
    assert.deepEqual(await form(a, "/dmca", { ...original, contact: { ...contact, ...changes } }), rejected);
  assert.deepEqual(await send(a, "file", original.signed), rejected);
  for (const changes of [{ ownership: proof(66) }, { claim: proof(66) }, { evidence: proof(66) }])
    assert.deepEqual(await form(a, "/dmca", await packet(a, "/dmca", changes)), rejected);
  const name = { scope: "name", id: proof(8), namespace: a.id };
  const { data, nonce } = original.signed.event;
  const signed = await submit(a, { ...data, targets: [name] }, { nonce });
  assert.deepEqual(await form(a, "/dmca", { signed, contact }), rejected);
  await send(operator, "collision", true);
  assert.deepEqual(await form(a, "/dmca", original), rejected);
  await send(operator, "collision", false);
  assert.deepEqual(await send(a, "official", original, "standing"), rejected);
  assert.deepEqual(await send(operator, "contact-counts"), { contacts: 0, reads: 0 });
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 1 });
});
