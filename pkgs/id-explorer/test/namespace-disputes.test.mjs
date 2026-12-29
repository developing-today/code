import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { applyDispute, disputeFreeze, disputeView, initializeDisputes } from "../src/namespace-disputes.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const [owner, prior, reporter, admin, verified] = [..."abcde"].map(c => "u-" + c.repeat(64));
const windowMs = 14 * 86_400_000;
const rationale = "The claim was reviewed";
const dismissed = [{ kind: "dismiss" }];
const refused = callback => assert.throws(callback, { code: "dispute" });

function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  initializeDisputes(sql);
  sql("CREATE TABLE changes(kind TEXT, value TEXT, until_ms INTEGER)");
  const root = { namespace: id(1), era: id(2), owner, classification: "public",
    claimClass: "standard", raw: "Studio", normalized: "studio" };
  const trust = {
    verifiedIdentity: (actor, ns, proof) => actor === verified && ns === root.namespace && proof === id(3),
    disputeEvidence: (_, ns, proof) => ns === root.namespace && proof !== id(99),
    newEvidence: (_, proof) => proof !== id(98),
    publicText: text => !text.includes("secret"),
  };
  let now = Date.UTC(2024, 1, 15, 17), seq = 100;
  // The signed catalog front end supplies the authenticated actor and
  // current era. Model its synchronous transaction and authority callbacks.
  function act(actor, operation, data, overrides = {}) {
    const event = { schema: "id.namespace.control/v1", actor, namespace: root.namespace,
      era: root.era, operation, at: now, nonce: crypto.randomUUID(), data };
    return storage.transactionSync(() => applyDispute({
      event, id: id(++seq), sql, root, trust, now, operator: actor === admin,
      acts: who => who === actor, priorOwner: who => who === prior,
      force: recipient => sql("INSERT INTO changes VALUES('transfer',?,NULL)", recipient),
      rename: (raw, until) => sql("INSERT INTO changes VALUES('rename',?,?)", raw, until),
      revokeClaim: () => sql("INSERT INTO changes VALUES('revoke',NULL,NULL)"),
      ...overrides,
    }));
  }
  return {
    sql, act, root, trust, advance: ms => { now += ms; },
    freeze: () => disputeFreeze(sql, root.namespace),
    view: (ceiling = "public", operator = false) => disputeView(sql, root.namespace, ceiling, root.classification, operator),
    file: (actor = reporter, ground = "abuse", evidence = id(3)) => act(actor, "file", { ground, evidence }).caseId,
    screen: (caseId, accepted = true) => act(admin, "screen", { caseId, accepted, rationale }),
    decide: (caseId, remedies = dismissed, hooks) => act(admin, "decide", { caseId, remedies, rationale }, hooks),
  };
}

test("each ground checks its trusted claimant and proof before a nonfreezing filing", t => {
  const { file, act, sql, root, trust, freeze, screen, view } = fixture(t);
  for (const [actor, grounds] of [[prior, ["theft", "coercion", "error"]],
    [verified, ["impersonation", "infringement"]], [admin, ["operator"]]]) {
    for (const ground of grounds) {
      refused(() => file(reporter, ground));
      const caseId = file(actor, ground);
      assert.equal(freeze(), "none");
      refused(() => act(actor === admin ? owner : actor, "screen", { caseId, accepted: true, rationale }));
      assert.deepEqual(screen(caseId, false).outcome, ["dismiss"]);
      refused(() => screen(caseId));
    }
  }
  for (const cls of ["primary", "reserved", "unknown"]) {
    root.claimClass = cls;
    refused(() => file());
  }
  root.claimClass = "verified";
  refused(() => file(verified, "impersonation", id(4)));
  refused(() => file(reporter, "bogus"));
  refused(() => file(reporter, "abuse", "bad"));
  refused(() => file(reporter, "abuse", id(99)));
  refused(() => act(reporter, "file", { ground: "abuse", evidence: id(3), operator: true }));
  trust.disputeEvidence = async () => true;
  refused(() => file());
  delete trust.disputeEvidence;
  refused(() => file());
  assert.equal(view().length, 6);
  assert.equal(freeze(), "none");
  assert.deepEqual(sql("SELECT * FROM namespace_dispute_notices"), []);
});

test("an abuse reporter is not a party and the notified owner has a bounded, extendible window", t => {
  const { sql, act, root, advance, file, screen, decide, freeze, view } = fixture(t);
  const caseId = file();
  assert.equal(freeze(), "none");
  refused(() => act(admin, "emergency", { caseId, full: true, rationale }));
  // Owner changes while an unscreened case has no control effect.
  root.owner = verified;
  root.era = id(9);
  const { deadline } = screen(caseId);
  assert.equal(deadline, Date.UTC(2024, 1, 29, 17));
  assert.equal(freeze(), "control");
  refused(() => act(reporter, "evidence", { caseId, evidence: id(4) }));
  refused(() => act(owner, "evidence", { caseId, evidence: id(4) }));
  act(verified, "evidence", { caseId, evidence: id(4) });
  refused(() => act(verified, "evidence", { caseId, evidence: id(4) }));
  advance(windowMs - 1);
  refused(() => decide(caseId));
  refused(() => act(verified, "extend", { caseId, rationale }));
  assert.equal(act(admin, "extend", { caseId, rationale }).deadline, deadline + windowMs);
  refused(() => act(admin, "extend", { caseId, rationale }));
  initializeDisputes(sql);
  assert.deepEqual(sql("SELECT recipient,deadline,delivered FROM namespace_dispute_notices ORDER BY created"),
    [deadline, deadline + windowMs].map(until => ({ recipient: verified, deadline: until, delivered: null })));
  advance(windowMs + 1);
  refused(() => act(verified, "evidence", { caseId, evidence: id(5) }));
  refused(() => act(verified, "decide", { caseId, remedies: dismissed, rationale }));
  decide(caseId);
  refused(() => act(reporter, "appeal", { caseId, evidence: id(5) }));
  assert.equal(freeze(), "none");
  for (const audience of [view(), view("private"), view("public", true)]) {
    assert.deepEqual(audience[0].outcome, ["dismiss"]);
    assert.equal(audience[0].rationale, rationale);
    for (const secret of [reporter, verified, id(3), id(4), "abuse"])
      assert.ok(!JSON.stringify(audience).includes(secret));
  }
  const [internal] = view("internal", true);
  assert.equal(internal.filer, reporter);
  assert.deepEqual(internal.evidence, [id(3), id(4)]);
  assert.equal(internal.events[0].id, caseId);
});

test("overlapping screened cases retain the strongest freeze and log escalation and release", t => {
  const { act, advance, file, screen, decide, freeze, view } = fixture(t);
  const first = file(), second = file(prior, "theft"), third = file(admin, "operator");
  for (const caseId of [first, second, third]) screen(caseId);
  const emergency = { caseId: first, full: true, rationale };
  refused(() => act(owner, "emergency", emergency));
  for (const text of ["", "secret evidence", reporter, id(3)])
    refused(() => act(admin, "emergency", { ...emergency, rationale: text }));
  assert.equal(freeze(), "control");
  act(admin, "emergency", emergency);
  refused(() => act(admin, "emergency", emergency));
  assert.deepEqual(view("sensitive"), []);
  assert.equal(view("internal", true).length, 3);
  advance(windowMs);
  decide(second);
  assert.equal(freeze(), "full");
  act(admin, "emergency", { ...emergency, full: false });
  assert.equal(freeze(), "control");
  const { history } = view().find(row => row.caseId === first);
  assert.deepEqual(history.filter(e => e.operation === "emergency").map(e => [e.full, e.rationale]),
    [[true, rationale], [false, rationale]]);
  decide(first);
  assert.equal(freeze(), "control");
  decide(third);
  assert.equal(freeze(), "none");
});

test("mixed adjudication uses the original root, calendar redirect and one atomic commit", t => {
  const { sql, advance, file, screen, decide, freeze, view } = fixture(t);
  const caseId = file(prior, "coercion");
  screen(caseId);
  advance(windowMs);
  const transfer = { kind: "transfer", recipient: prior };
  const rename = { kind: "rename", raw: "Alternate" };
  const annotation = { kind: "annotate", text: "This name has moved" };
  for (const invalid of [[], [rename, rename], [...dismissed, transfer], [rename, { kind: "revoke" }],
    [{ ...transfer, recipient: owner }], [{ ...transfer, recipient: "guest" }], [{ ...transfer, fee: 0 }],
    [{ ...annotation, text: "secret" }], [{ kind: "unsupported" }]]) refused(() => decide(caseId, invalid));
  const remedies = [rename, annotation, transfer];
  assert.throws(() => decide(caseId, remedies, { rename() {
    assert.deepEqual(sql("SELECT kind FROM changes"), [{ kind: "transfer" }]);
    throw Error("name taken");
  } }), /name taken/);
  assert.deepEqual(sql("SELECT * FROM changes"), []);
  assert.equal(freeze(), "control");
  const redirectUntil = Date.UTC(2025, 1, 28, 17);
  assert.equal(decide(caseId, remedies).redirectUntil, redirectUntil);
  assert.deepEqual(sql("SELECT * FROM changes ORDER BY rowid"), [
    { kind: "transfer", value: prior, until_ms: null },
    { kind: "rename", value: "Alternate", until_ms: redirectUntil },
  ]);
  const [result] = view();
  assert.deepEqual(result.outcome, ["rename", "annotate", "transfer"]);
  assert.equal(result.history.at(-1).annotation, annotation.text);
  assert.ok(!JSON.stringify(result).includes(prior));
  assert.equal(freeze(), "none");
});

test("one appeal requires distinct, attested new evidence and a second operator decision", t => {
  const { sql, act, advance, file, screen, decide, freeze, view, root } = fixture(t);
  const caseId = file(prior, "error");
  const appeal = (actor, evidence) => act(actor, "appeal", { caseId, evidence });
  screen(caseId);
  refused(() => appeal(owner, id(4)));
  advance(windowMs);
  decide(caseId, [{ kind: "transfer", recipient: prior }]);
  root.owner = prior;
  root.era = id(8);
  refused(() => appeal(reporter, id(4)));
  refused(() => appeal(owner, id(3)));
  refused(() => appeal(owner, id(98)));
  assert.equal(appeal(owner, id(4)).status, "appealed");
  assert.equal(freeze(), "none");
  refused(() => decide(caseId));
  assert.equal(screen(caseId).round, 1);
  assert.equal(freeze(), "control");
  assert.deepEqual(sql("SELECT recipient FROM namespace_dispute_notices ORDER BY created"),
    [{ recipient: owner }, { recipient: prior }]);
  advance(windowMs);
  refused(() => act(owner, "decide", { caseId, remedies: dismissed, rationale }));
  decide(caseId, [{ kind: "revoke" }]);
  refused(() => appeal(prior, id(5)));
  assert.equal(freeze(), "none");
  assert.deepEqual(sql("SELECT kind FROM changes ORDER BY rowid"), [{ kind: "transfer" }, { kind: "revoke" }]);
  assert.deepEqual(view()[0].history.filter(e => e.operation === "decide").map(e => [e.round, e.outcome]),
    [[0, ["transfer"]], [1, ["revoke"]]]);
});

test("the original and current namespace classifications both constrain dispute visibility", t => {
  const { root, file, screen, view } = fixture(t);
  root.classification = "private";
  screen(file(verified, "infringement"));
  assert.deepEqual(view(), []);
  assert.deepEqual(view("internal", true), []);
  assert.equal(view("private")[0].filer, undefined);
  assert.equal(view("private", true)[0].filer, verified);
  root.classification = "public";
  assert.deepEqual(view("internal", true), []);
  root.classification = "sensitive";
  assert.deepEqual(view("sensitive", true), []);
});
