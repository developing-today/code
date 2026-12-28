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
import { playerFixture } from "./namespace-play-fixture.mjs";
import { scoreRoutes } from "./namespace-score-fixture.mjs";

const proof = n => digest(Uint8Array.of(n));
test("signed operator suspension after scoring revokes cached ranks and exact resubmissions", t => exercise(t, "clear"));
test("signed counter restoration re-evaluates the original stored rank", t => exercise(t, "counter"));
test("a restored counter never cancels an independent suspension", t => exercise(t, "overlap"));

test("signed binding, name and namespace suspensions gate private play, replay eligibility and rank", t => exercise(t, "named"));

async function exercise(t, mode) {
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
  async function login(keys) {
    const pair = keys ?? await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const { actor, cookie } = await signIn({
      dispatchFetch: (url, init) => accounts.handle(new Request(url, init)),
    }, pair);
    const primary = await accounts.namespaces.primary(actor);
    const request = () => new Request(origin + "/private", { method: "POST", headers: { origin, cookie } });
    const sign = (operation, data) => signControl(pair.privateKey, {
      schema: "id.namespace.control/v1", actor, namespace: primary.genesis.id, era: primary.proof.id,
      at: Date.now(), nonce: crypto.randomUUID(), operation, data,
    });
    return { actor, request, sign, pair };
  }
  const reporter = await login(), owner = await login();
  let operator = await login(), invalid = true;
  const observations = [];
  const intake = new TakedownIntake(accounts, {
    key: actor => actor.slice(2), operator: actor => actor === operator.actor, ceiling: () => "private",
    goodStanding: () => true, objectOwner: () => owner.actor,
    disputeEvidence: (actor, id, data, ground) => actor === owner.actor && ground === "takedown" && data === proof(20),
    publicText: text => text === "reviewed",
    pervasive: () => proof(37),
    reconsider(target, decision, outcome) {
      const eligible = policy.inspect({ target: target.id }).eligible;
      const proofId = digest(new TextEncoder().encode(JSON.stringify({ target, decision, outcome, eligible })));
      observations.push({ target, decision, outcome, eligible, proofId });
      return invalid ? "invalid-proof" : proofId;
    },
    subject: target => ({ ...target, proof: proof(3), classification: "private" }),
    assess: () => ({ matter: proof(40), grounds: proof(41), tier: "statement", credible: true, classification: "private" }),
  });
  const policy = new TakedownPolicy(accounts.namespaces);
  const fixture = await playerFixture(t, policy, mode === "named" ? db : undefined);
  const routes = scoreRoutes(t, fixture);
  const original = await fixture.play();
  if (mode === "named") {
    const { namespace, binding, target } = fixture.a;
    const nameId = digest(new TextEncoder().encode(fixture.a.name));
    const signedTrace = ledger => JSON.parse(fixture.sql(
      "SELECT record FROM namespace_resolution_ledgers WHERE id=?", ledger)[0].record).event.trace;
    assert.equal((await routes.submit(original.bundle)).verified, true);
    const signatures = fixture.state.signatures;
    for (const [scope, subject] of [["binding", binding], ["name", nameId], ["namespace-resolution", namespace]]) {
      const { id: filing } = await intake.file(reporter.request(), await reporter.sign("request-takedown", {
        type: "T1", targets: [{ namespace, scope, id: subject }], reason: "Private allegation", evidence: [],
      }));
      const annotated = await fixture.play();
      assert.equal(annotated.target, target);
      const trace = signedTrace(annotated.ledger);
      assert.deepEqual(trace.takedowns, [{ scope, state: "annotated", rationale: "impersonation",
        label: "under takedown review" }]);
      for (const hidden of [filing, reporter.actor, "Private allegation", "Private reason"])
        assert.equal(JSON.stringify(trace).includes(hidden), false);
      const live = await fixture.open().start(() => assert.fail("unexpected change"));
      const rule = (state, prior) => operator.sign("decide-takedown", {
        filing, item: 0, prior, state, rationale: "impersonation", reason: "Private reason",
      });
      const { id } = await intake.decide(operator.request(), await rule("suspended", null));
      assert.equal(policy.inspect({ target }).eligible, true);
      assert.equal(policy.inspect({ target, binding, nameId, namespace }).eligible, false);
      assert.throws(() => live.view());
      await assert.rejects(fixture.play());
      if (scope === "binding") {
        const pinned = fixture.state.records;
        fixture.state.records = [];
        const next = await fixture.play(() => true);
        assert.equal(next.target, fixture.b.target);
        const skipped = signedTrace(next.ledger);
        assert.deepEqual(skipped.takedowns, [{ scope, state: "suspended", rationale: "impersonation" }]);
        assert.equal(skipped.ranking.winner, fixture.b.binding);
        fixture.state.records = pinned;
      }
      fixture.state.rank = false;
      const exact = await fixture.open().replay(original.bundle);
      assert.equal(exact.replayed, true);
      assert.equal(exact.retracted, true);
      assert.equal(exact.target, target);
      assert.equal(exact.binding, binding);
      assert.deepEqual((await routes.league()).rows, []);
      assert.equal((await routes.verify(original.runId)).status, "ineligible_or_withdrawn");
      await intake.decide(operator.request(), await rule("clear", id));
      assert.equal((await fixture.open().replay(original.bundle)).retracted, false);
      assert.equal((await routes.league()).rows[0].runId, original.runId);
      assert.equal(fixture.state.signatures, signatures);
      assert.deepEqual(signedTrace(annotated.ledger), trace);
      fixture.state.rank = true;
      if (scope === "binding") {
        let confirmed = false;
        const restored = await fixture.play(change => {
          assert.equal(change.previous, fixture.b.target);
          assert.equal(change.target, target);
          confirmed = true;
          return true;
        });
        assert.equal(confirmed, true);
        assert.equal(restored.target, target);
      }
    }
    return;
  }
  const pending = await fixture.play();
  const subject = { scope: "object", id: original.target, namespace: null };
  const { id: filing } = await intake.file(reporter.request(), await reporter.sign("request-takedown", {
    type: "T4", targets: [subject], reason: "Private report", evidence: [],
  }));
  assert.equal(policy.inspect({ target: original.target }).withheld, false);
  const result = await routes.submit(original.bundle);
  assert.equal(result.verified, true);
  assert.equal((await routes.league()).rows[0].runId, original.runId);
  const decision = (state, prior, rationale, itemFiling = filing) => operator.sign("decide-takedown", {
    filing: itemFiling, item: 0, prior, state, rationale, reason: "Private decision",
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
  if (mode === "clear") {
    await intake.decide(operator.request(), await decision("clear", id, "not-substantiated"));
    assert.equal((await routes.league()).rows[0].runId, original.runId);
    return;
  }

  let other, second;
  if (mode === "overlap") {
    const next = await login();
    other = (await intake.file(next.request(), await next.sign("request-takedown", {
      type: "T4", targets: [subject], reason: "Separate report", evidence: [],
    }))).id;
    second = (await intake.decide(operator.request(), await decision("suspended", null, "abusive-content", other))).id;
  }
  let prior = id;
  const act = async (user, action, details) => {
    const signed = await user.sign("review-takedown", { decision: id, prior, action, details });
    const result = await intake.review(user.request(), signed);
    prior = result.id;
    return prior;
  };
  await act(operator, "send", {});
  const dispute = await act(owner, "counter", { evidence: proof(20) });
  await act(operator, "screen", { accepted: true, rationale: "reviewed" });
  assert.deepEqual((await routes.league()).rows, []);
  const signatures = fixture.state.signatures;
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  t.mock.timers.tick(15 * 86400000);
  operator = await login(operator.pair);
  const restore = await operator.sign("review-takedown", { decision: id, prior, action: "decide",
    details: { outcome: "restore", rationale: "reviewed" } });
  const review = () => intake.reviews(operator.request(), id);
  const notices = () => intake.notices(operator.request(), { decision: id, review: true });
  const before = await review();
  await assert.rejects(intake.review(operator.request(), restore), /takedown-intake-refused/);
  assert.equal(observations[0].eligible, !other);
  assert.deepEqual(await review(), before);
  assert.equal((await notices())[0].status.status, "evidence");
  assert.equal(policy.inspect({ target: original.target }).withheld, true);
  assert.deepEqual((await routes.league()).rows, []);
  invalid = false;
  const outcome = await intake.review(operator.request(), restore);
  assert.deepEqual(await intake.review(operator.request(), restore), outcome);
  assert.equal(observations.length, 2);
  const last = (await review()).reviews.at(-1);
  assert.equal(last.dispute, dispute);
  assert.equal(last.effect, "clear");
  assert.deepEqual(observations[1], { target: subject, decision: id, outcome: outcome.id,
    eligible: !other, proofId: last.reconsidered });
  assert.equal((await notices())[0].status.status, "decided");
  if (other) {
    assert.deepEqual((await routes.league()).rows, []);
    assert.equal((await fixture.open().replay(original.bundle)).retracted, true);
    await intake.decide(operator.request(), await decision("clear", second, "not-substantiated", other));
  }
  assert.equal(policy.inspect({ target: original.target }).eligible, true);
  assert.equal((await fixture.open().replay(original.bundle)).retracted, false);
  const rows = (await routes.league()).rows;
  assert.deepEqual(rows.map(row => row.runId), [original.runId]);
  assert.equal(fixture.state.signatures, signatures);
}
