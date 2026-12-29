import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { readEscalation } from "../player/isolation/denial-store.mjs";
import { signDecision } from "../player/isolation/launch.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { commitment, hex, verifies } from "../src/payments/signing.mjs";
import { harnessFixture, step, tick } from "./payments-reader-fixture.mjs";
import { owner } from "./release-fixture.mjs";

const effects = { op: "effects" };
const ask = [step, step, effects];
const clock = { op: "time.tick" };

async function permission(t, { scope = clock, ceiling = scope, noAdditional = false,
  after = { subscribe: ["time.tick:50"] }, lifetime = "standing", uses = 2 } = {}) {
  const request = { id: "read-access", cap: "permission.request", args: {
    scope, maxUses: 3, expires: Date.now() + 45_000, reason: "Only for this viewer",
  } };
  const f = await harnessFixture(t, {
    priv: { askedFor: [], canAskFor: ceiling ? [ceiling] : [], noAdditional },
    wants: { requests: [request] }, after,
  });
  const decisions = [], prompts = [], changes = [];
  const escalation = {
    appKey: "b".repeat(64),
    pause() { changes.push("pause"); return () => changes.push("resume"); },
    prompt(model) { prompts.push(model); return [{ action: lifetime, maxUses: uses }]; },
    retain(item) { decisions.push(item); return item.id; },
  };
  async function open(controls = {}) {
    const session = await f.wallet();
    const { app, open } = await f.publish(session, { escalation, ...controls });
    return { app, player: await open(), close: session.close };
  }
  return { ...f, decisions, dialogs: prompts, changes, request, start: open };
}

test("#32571 a signed kept permission survives rotation with no extra uses and no new prompt", async t => {
  const f = await permission(t);
  const first = await f.start();
  const played = await first.player.run({ actions: [...ask, tick] });
  assert.ok(played.ok, played.reason);
  assert.deepEqual(f.changes, ["pause", "resume"]);
  assert.equal(f.prompts.length, 0);
  const item = f.decisions[0];
  const { event } = await readEscalation(item, f.keys.publicKey);
  const { capability, actor, binding } = event.delegation;
  const signer = hex(await crypto.subtle.exportKey("raw", f.keys.publicKey));
  assert.deepEqual(actor, { mode: "direct", principal: owner, signer });
  assert.equal(capability.issuer, signer);
  assert.equal(capability.delegate, first.app.app);
  assert.equal(binding, first.app.binding);
  assert.equal(event.appKey, f.registry.head(f.id).key);
  assert.equal(capability.session, null);
  assert.equal(capability.end, f.request.args.expires);
  assert.deepEqual(capability.scopes, [{ op: "time.tick", maxUses: 2, expires: capability.end }]);
  assert.equal(event.outOfCeiling, false);
  assert.ok(!new TextDecoder().decode(item.bytes).includes(f.request.args.reason));
  const [firstUse] = f.objects();
  assert.equal(firstUse.schema, "id.wallet.permission-usage/v1");
  assert.equal(firstUse.event.actor.capability_id, item.id);
  assert.equal(firstUse.event.actor.chain_hash, commitment("chain", [item.id]));
  assert.equal(firstUse.event.binding, binding);
  assert.equal(firstUse.proof.body.subject, graphRecord(firstUse.event).id);
  const rotated = await first.app.rotate();
  first.close();
  const second = await f.start();
  assert.ok((await second.player.run({ actions: [...ask, tick] })).ok);
  assert.equal(f.decisions.length, 1);
  assert.equal(f.dialogs.length, 1);
  const change = f.objects().at(-1);
  assert.equal(change.event.actor.signer, rotated.key);
  assert.equal(change.event.binding, rotated.id);
  assert.equal(change.event.actor.capability_id, item.id);
  assert.notEqual(change.event.session, firstUse.event.session);
  const saved = JSON.parse(f.db.sql.exec("SELECT proof FROM wallet_kept").toArray()[0].proof);
  assert.equal(JSON.parse(saved.record).uses, 2);
  await f.transition("revoke");
  for (const entry of f.objects()) {
    const { proof } = entry;
    assert.ok(await verifies(entry.event.actor.signer, proof.signature, proof.domain, proof.body));
    assert.equal(entry.decision, new TextDecoder().decode(item.bytes));
  }
});

test("#32571 a signed additional graph permission preserves the admitted inventory and narrowed lifetime", async t => {
  const blob = new TextEncoder().encode("public fixture"), ref = digest(blob);
  const scope = { op: "graph.get", ref }, ceiling = { ...scope, namespace: "team-*", path: "media/**", maxUses: 3 };
  const f = await permission(t, { scope, ceiling, after: { requests: [{ cap: scope.op, id: "read", args: { ref } }] },
    lifetime: "once" });
  const { player } = await f.start({ grants: new Set([ref]), publicGraph: {
    policy: "public", scopeFor: () => ({ namespace: "team-one", path: "media/album" }),
    resolve: () => ({ visibility: "public" }), local: () => blob,
  } });
  const result = await player.run({ actions: [...ask, effects] });
  assert.ok(result.ok, result.reason);
  assert.deepEqual(result.events[0].bytes, blob);
  const { event } = await readEscalation(f.decisions[0], f.keys.publicKey);
  const { capability } = event.delegation;
  assert.equal(capability.once, true);
  assert.deepEqual(capability.scopes[0], { ...ceiling, maxUses: 1, expires: event.grant.expires });
  assert.equal(capability.session, event.session);
  assert.equal(f.objects()[0].event.key, ref);
  const excess = await player.run({ actions: [...ask, effects, effects] });
  assert.equal(excess.reason, "capability");
  assert.equal(f.objects().length, 2);
});

test("#32571 warned exception is signed, but no-additional never reaches policy or the signer", async t => {
  const f = await permission(t, { ceiling: null, lifetime: "session" });
  const { player } = await f.start();
  assert.ok((await player.run({ actions: [...ask, tick] })).ok);
  assert.ok(f.dialogs[0].requests[0].warning);
  const { event } = await readEscalation(f.decisions[0], f.keys.publicKey);
  assert.equal(event.outOfCeiling, true);
  assert.equal(event.delegation.ceiling, null);
  assert.equal(event.delegation.capability.session, event.session);
  for (const change of [e => e.outOfCeiling = false, e => e.delegation.capability.depth = 1,
    e => e.delegation.capability.scopes[0].maxUses++, e => e.delegation.actor.principal = "other"]) {
    const copy = structuredClone(event);
    change(copy);
    const { record, signature } = await signDecision(f.keys, copy);
    const bytes = new TextEncoder().encode(JSON.stringify({ record, signature: hex(signature) }));
    const file = { ...f.decisions[0].file, hash: digest(bytes), size: bytes.length };
    await assert.rejects(readEscalation({ id: descriptor(file), bytes, file }, f.keys.publicKey));
  }
  const blocked = await permission(t, { noAdditional: true, after: {} });
  assert.ok((await (await blocked.start()).player.run({ actions: ask })).ok);
  assert.equal(blocked.dialogs.length, 0);
  assert.deepEqual(blocked.decisions, []);
  assert.deepEqual(blocked.objects(), []);
});

test("#32571 a failed permission audit write withholds the connected app result", async t => {
  const f = await permission(t, { lifetime: "once" });
  const { player } = await f.start();
  f.db.sql.exec(`CREATE TRIGGER fail_usage BEFORE INSERT ON wallet_launch_objects
    WHEN json_extract(NEW.data,'$.schema')='id.wallet.permission-usage/v1'
    BEGIN SELECT RAISE(ABORT,'audit unavailable'); END`);
  const result = await player.run({ actions: [...ask, tick] });
  assert.equal(result.reason, "capability");
  assert.equal(result.results, undefined);
  assert.deepEqual(f.objects(), []);
});
