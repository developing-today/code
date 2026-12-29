import assert from "node:assert/strict";
import test from "node:test";
import { signControl, verifyControl } from "../src/namespace-control-signatures.mjs";
import { formPacket } from "../src/takedown-form.mjs";
import { fixture, proof } from "./takedown-fixture.mjs";

function draft(actor, targets = 2, records = 2) {
  const fields = new FormData();
  fields.set("track", "general");
  fields.set("reason", "Private report");
  fields.set("type", "T4");
  for (let i = 0; i < targets; i++) {
    fields.append("scope", i ? "name" : "object");
    fields.append("target", proof(200 + i));
    fields.append("namespace", i ? actor.id : "");
  }
  for (let i = 0; i < records; i++) {
    fields.append("kind", "support");
    fields.append("evidence", proof(120 + i));
  }
  return fields;
}

test("workerd: a full scoped bundle stays in order through signing, filing and operator review", async t => {
  const { a, operator, send, form } = await fixture(t);
  const packet = await formPacket("/takedown", draft(a, 16, 32), {
    principal: () => ({ actor: a.actor, namespace: a.id, era: a.era }),
    sign: event => signControl(a.keys.privateKey, event),
  });
  assert.ok(await verifyControl(a.keys.publicKey, packet.signed));
  assert.ok((await form(a, "/takedown", packet)).id);
  const [summary] = await send(operator, "queue");
  const { reports } = await send(operator, "reports", summary);
  assert.equal(reports.length, 1);
  const { targets, evidence } = reports[0].signed.event.data;
  assert.deepEqual(targets, Array.from({ length: 16 }, (_, i) => ({
    id: proof(200 + i), scope: i ? "name" : "object", namespace: i ? a.id : null,
  })));
  assert.deepEqual(evidence, Array.from({ length: 32 }, (_, i) => ({ kind: "support", id: proof(120 + i) })));
  assert.equal((await send(null, "log")).cases.length, 0);
});

test("incomplete, duplicate, oversized or ambiguous rows cannot reach signing", async () => {
  const actor = { id: proof(3) };
  let signed = 0;
  const host = {
    principal: () => ({ actor: "u-" + "1".repeat(64), namespace: actor.id, era: proof(7) }),
    sign: () => ++signed,
  };
  for (const change of [
    fields => fields.delete("scope"),
    fields => fields.delete("namespace"),
    fields => fields.set("namespace", actor.id),
    fields => fields.delete("kind"),
    fields => fields.append("reason", "other"),
    fields => fields.append("target", proof(222)),
    fields => { fields.append("evidence", proof(120)); fields.append("kind", "provenance"); },
    fields => { fields.append("scope", "object"); fields.append("target", proof(200)); fields.append("namespace", actor.id); },
    fields => fields.set("type", "T2"),
    fields => fields.set("reason", "   "),
    fields => { fields.delete("target"); fields.append("target", proof(200)); fields.append("target", ""); },
  ]) {
    const fields = draft(actor);
    change(fields);
    await assert.rejects(formPacket("/takedown", fields, host), /takedown-intake-refused/);
  }
  for (const fields of [draft(actor, 17, 1), draft(actor, 1, 33)])
    await assert.rejects(formPacket("/takedown", fields, host), /takedown-intake-refused/);
  assert.equal(signed, 0);
});

test("claim lookup cannot silently add a target or carry a stale principal into confirmation", async () => {
  const actor = { id: proof(3) };
  const fields = draft(actor, 1, 1);
  for (const [name, value] of Object.entries({
    track: "official", realName: "Example", address: "Test Street", claim: proof(71), ownership: proof(70), target: "",
  })) fields.set(name, value);
  let era = proof(7), lookups = 0, signed = 0;
  const host = {
    principal: () => ({ actor: "u-" + "1".repeat(64), namespace: actor.id, era }),
    resolveClaim: () => {
      lookups++;
      era = proof(8);
      return { scope: "name", id: proof(4), namespace: actor.id };
    },
    sign: () => ++signed,
  };
  await assert.rejects(formPacket("/dmca", fields, host), /takedown-intake-refused/);
  assert.equal(lookups, 1);
  fields.append("target", proof(200));
  fields.append("scope", "object");
  fields.append("namespace", "");
  await assert.rejects(formPacket("/dmca", fields, host), /takedown-intake-refused/);
  assert.equal(lookups, 1);
  assert.equal(signed, 0);
});
