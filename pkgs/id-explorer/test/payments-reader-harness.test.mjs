import assert from "node:assert/strict";
import test from "node:test";
import { verifyDecision } from "../player/isolation/launch.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { verifies } from "../src/payments/signing.mjs";
import { harnessFixture, step, tick } from "./payments-reader-fixture.mjs";
import { owner } from "./release-fixture.mjs";

test("#32570 private connected reader signs and restores a narrowed grant across app rotation", async t => {
  const f = await harnessFixture(t), first = await f.wallet();
  const { app, open } = await f.publish(first);
  const player = await open();
  for (const prop of ["launchDelegate", "wallet", "signApp", "record", "challenge", "launchPolicy"])
    assert.ok(!(prop in player));
  const played = await player.run({ actions: [step, step, tick] });
  assert.ok(played.ok, played.reason);
  assert.equal(played.grant, "standing");
  assert.deepEqual(f.decisions, [owner]);
  assert.equal(f.prompts.length, 1);
  assert.equal(f.prompts[0].recipient.app, app.app);
  assert.ok(await verifyDecision(f.keys.publicKey, f.signed[0]));
  const [grant, use] = f.objects();
  const event = JSON.parse(grant.proof.record);
  assert.equal(event.capability.delegate, app.app);
  assert.deepEqual(event.capability.scopes, [{ op: "time.tick", maxUses: 1 }]);
  assert.equal(use.event.actor.capability_id, grant.id);
  assert.equal(use.event.actor.principal, owner);
  assert.equal(use.event.binding, app.binding);
  assert.equal(use.proof.body.subject, graphRecord(use.event).id);
  assert.ok(await verifies(use.event.actor.signer, use.proof.signature, "app-record", use.proof.body));
  assert.equal((await player.run({ actions: [step, step, tick, tick] })).reason, "capability");
  assert.equal(f.objects().length, 2);
  const rotated = await app.rotate();
  first.close();
  const second = await f.wallet();
  const fresh = await (await f.publish(second)).open();
  assert.ok((await fresh.run({ actions: [step, step, tick] })).ok);
  assert.equal(f.prompts.length, 1);
  const restored = f.objects().at(-1);
  assert.equal(restored.event.actor.capability_id, grant.id);
  assert.equal(restored.event.actor.signer, rotated.key);
  assert.equal(restored.event.previous, use.id);
  assert.equal(restored.event.totals["time.tick"], 2);
  assert.equal(restored.event.binding, rotated.id);
});

test("#32570 an authenticated wallet and a live reader are both required before launch", async t => {
  const f = await harnessFixture(t);
  for (const wallet of [await f.wallet("u-" + "2".repeat(64)), await f.wallet(owner, { standing: null }),
    { wallet: { signal: new AbortController().signal } }]) {
    const { open } = await f.publish(wallet);
    await assert.rejects(open(), /reader-unavailable/);
  }
  const active = await f.wallet();
  const { open } = await f.publish(active);
  const settings = active.wallet.settings;
  const player = await open();
  await settings.save(await settings.read(), []);
  assert.ok(player.signal.aborted);
  await assert.rejects(open(), /reader-unavailable/);
  assert.equal(f.prompts.length, 0);
  assert.deepEqual(f.objects(), []);
});

test("#32570 removing the account during launch cannot mint a grant or release a worker result", async t => {
  const f = await harnessFixture(t, { launch() {
    f.db.sql.exec("DELETE FROM web_sessions WHERE hash=?", f.session);
    return { selected: ["time.tick"] };
  } });
  const { open } = await f.publish(await f.wallet());
  const player = await open();
  await assert.rejects(player.run({ actions: [step, step, tick] }), /release-unavailable/);
  assert.ok(player.signal.aborted);
  assert.deepEqual(f.signed, []);
  assert.deepEqual(f.objects(), []);
  assert.equal(f.custody.log(f.id).length, 0);
});

test("#32570 refusal runs the connected app with no grant and leaves user effects unavailable", async t => {
  const f = await harnessFixture(t, { launch: () => null });
  const { open } = await f.publish(await f.wallet());
  const player = await open();
  const self = await player.run({ actions: [{ op: "view" }] });
  assert.ok(self.ok, self.reason);
  assert.equal(self.grant, "no-grant");
  assert.equal((await player.run({ actions: [step, step, tick] })).reason, "capability");
  assert.ok(f.signed.every(item => JSON.parse(item.record).decision === "deny"));
  assert.equal(f.custody.log(f.id).length, 0);
});

test("#32570 explicit wallet lifetime still requires review at the inactivity boundary", async t => {
  const f = await harnessFixture(t, { launch: () => ({
    duration: "wallet-until-revoked", selected: ["time.tick"], uses: { "time.tick": 1 },
  }) });
  let now = Date.now();
  async function play() {
    const account = await f.wallet(owner, { now: () => now, windowMs: 3000 });
    const { open } = await f.publish(account);
    const player = await open();
    assert.ok((await player.run({ actions: [step, step, tick] })).ok);
    account.close();
  }
  await play();
  now += 2999;
  await play();
  assert.equal(f.prompts.length, 1);
  now += 3000;
  await play();
  assert.equal(f.prompts.length, 2);
  assert.equal(f.prompts[1].reason, "stale");
  assert.deepEqual(f.prompts[1].retained, ["time.tick"]);
  assert.equal(f.prompts[1].uses["time.tick"].value, 1);
  assert.equal(JSON.parse(f.signed.at(-1).record).walletLifetime, true);
});
