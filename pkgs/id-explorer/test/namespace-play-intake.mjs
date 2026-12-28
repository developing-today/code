// Run on a private combined build with the #32530 account stack installed.
// Both account signatures and the SQLite projections are real. No live
// authority, delivery, public score route or external client participates.
import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { TakedownIntake } from "../src/takedown-intake.mjs";
import { TakedownPolicy } from "../src/takedown-policy.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signIn, origin } from "./launchpad-fixture.mjs";
import { resolutionFixture } from "./namespace-play-fixture.mjs";
import { scoreRoutes } from "./namespace-score-fixture.mjs";

const proof = n => digest(Uint8Array.of(n));
test("signed operator suspension after scoring revokes cached ranks and exact resubmissions", async t => {
  const db = catalogDb();
  t.after(db.close);
  // Adapt numbered SQLite parameters in the account SQL to node:sqlite.
  const execute = db.sql.exec;
  db.sql.exec = (query, ...params) => {
    const bound = [];
    const positional = query.replace(/\?(\d+)/g, (_, index) => { bound.push(params[index - 1]); return "?"; });
    return execute(positional, ...(bound.length ? bound : params));
  };
  const accounts = new PublisherAccounts(db);
  async function login() {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const { actor, cookie } = await signIn({
      dispatchFetch: (url, init) => accounts.handle(new Request(url, init)),
    }, pair);
    const primary = await accounts.namespaces.primary(actor);
    const request = () => new Request(origin + "/private", { method: "POST", headers: { origin, cookie } });
    const sign = (operation, data) => signControl(pair.privateKey, {
      schema: "id.namespace.control/v1", actor, namespace: primary.genesis.id, era: primary.proof.id,
      at: Date.now(), nonce: crypto.randomUUID(), operation, data,
    });
    return { actor, request, sign };
  }
  const reporter = await login(), operator = await login();
  const intake = new TakedownIntake(accounts, {
    key: actor => actor.slice(2), operator: actor => actor === operator.actor, ceiling: () => "private",
    goodStanding: () => true, objectOwner: () => operator.actor,
    subject: target => ({ ...target, proof: proof(3), classification: "private" }),
    assess: () => ({ matter: proof(40), grounds: proof(41), tier: "statement", credible: true, classification: "private" }),
  });
  const policy = new TakedownPolicy(accounts.namespaces);
  const fixture = await resolutionFixture(t, policy);
  const routes = scoreRoutes(t, fixture);
  const original = await fixture.play();
  const pending = await fixture.play();
  const subject = { scope: "object", id: original.target, namespace: null };
  const { id: filing } = await intake.file(reporter.request(), await reporter.sign("request-takedown", {
    type: "T4", targets: [subject], reason: "Private report", evidence: [],
  }));
  assert.equal(policy.inspect({ target: original.target }).withheld, false);
  const result = await routes.submit(original.bundle);
  assert.equal(result.verified, true);
  assert.equal((await routes.league()).rows[0].runId, original.runId);
  const decision = (state, prior, rationale) => operator.sign("decide-takedown", {
    filing, item: 0, prior, state, rationale, reason: "Private decision",
  });
  const { id } = await intake.decide(operator.request(), await decision("suspended", null, "fraud-deception"));
  assert.equal(policy.inspect({ target: original.target }).withheld, true);
  assert.deepEqual((await routes.league()).rows, []);
  assert.equal((await routes.verify(original.runId)).status, "ineligible_or_withdrawn");
  assert.equal((await routes.submit(pending.bundle)).verified, false);
  await assert.rejects(fixture.play());
  const replay = await fixture.open().replay(original.bundle);
  assert.equal(replay.retracted, true);
  assert.equal(replay.replayed, true);
  assert.equal(replay.target, original.target);
  await intake.decide(operator.request(), await decision("clear", id, "not-substantiated"));
  assert.equal((await routes.league()).rows[0].runId, original.runId);
});
