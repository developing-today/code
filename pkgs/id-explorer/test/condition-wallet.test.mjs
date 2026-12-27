import assert from "node:assert/strict";
import test from "node:test";
import { conditionSettings } from "../player/isolation/condition-store.mjs";
import { conditionWallet } from "../player/isolation/condition-wallet.mjs";

const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const rules = [{ effect: "share", when: { all: [{ field: "maxUses", lte: 5 }, { field: "app", is: "notes" }] } }];
const ask = { scope: { op: "time.tick" }, maxUses: 3, expires: Date.now() + 60000 };
const release = { publisher: "studio", app: "notes", buildSha256: "1".repeat(64) };
async function fixture() {
  const db = new Map(), session = new AbortController();
  const store = {
    read: actor => structuredClone(db.get(actor)),
    commit(actor, revision, next) {
      if (revision !== (db.get(actor)?.revision ?? 0)) return false;
      db.set(actor, structuredClone(next));
      return true;
    },
  };
  const options = { keys: await pair(), user: "reader", signal: session.signal, store,
    prompt: () => { throw Error("unexpected prompt"); }, append: () => true };
  return { db, session, options };
}

test("only a valid signed wallet setting changes the separate-by-default rule", async () => {
  const { session, options } = await fixture();
  const prefs = conditionSettings(options);
  const first = await prefs.read();
  assert.equal(first.rideAlong.classify(ask, release), "separate");
  const input = structuredClone(rules);
  const saved = await prefs.save(first, input);
  input[0].effect = "block";
  assert.equal(saved.rideAlong.classify(ask, release), "share");
  assert.equal(saved.rideAlong.classify({ ...ask, maxUses: 6 }, release), "separate");
  assert.throws(() => { saved.rules[0].effect = "block"; });
  assert.ok(first.signal.aborted);
  assert.equal(first.rideAlong.classify(ask, release), "block");
  assert.deepEqual((await conditionSettings(options).read()).rules, rules);
  await assert.rejects(conditionSettings({ ...options, keys: await pair() }).read());
  const other = conditionSettings({ ...options, user: "other" });
  assert.deepEqual((await other.read()).rules, []);
  await assert.rejects(other.save(saved, []));
  session.abort();
  assert.ok(saved.signal.aborted);
  assert.equal(saved.rideAlong.classify(ask, release), "block");
  await assert.rejects(prefs.save(saved, []));
});

test("a stale writer cannot remove a newer restriction and a damaged row cannot load", async () => {
  const { options, db } = await fixture();
  const one = conditionSettings(options), two = conditionSettings(options);
  const older = await two.read();
  const winner = await one.save(await one.read(), [{ effect: "block", when: { field: "app", is: "notes" } }]);
  await assert.rejects(two.save(older, rules), /conflict/);
  assert.ok(older.signal.aborted);
  assert.equal(winner.rideAlong.classify(ask, release), "block");
  db.get(options.user).receipt.record += " ";
  await assert.rejects(one.read());
  assert.ok(winner.signal.aborted);
});

test("editing an active wallet ends the exact connected release and requires a fresh decision host", async () => {
  const { options } = await fixture();
  const wallet = await conditionWallet(options);
  let attached = false;
  const catalog = { watchPublication() { attached = true; return () => { attached = false; }; } };
  const host = { status: () => "active", releaseSignal: new AbortController().signal };
  const run = wallet.connect(catalog, release, host);
  assert.equal(attached, true);
  const before = await wallet.settings.read();
  await wallet.settings.save(before, rules);
  assert.equal(attached, false);
  assert.equal(run.hasArtifact(), false);
  assert.equal(wallet.signal.aborted, true);
  assert.throws(() => wallet.connect(catalog, release, host), /reopen/);
  const next = await conditionWallet(options);
  assert.equal((await next.settings.read()).rideAlong.classify(ask, release), "share");
});
