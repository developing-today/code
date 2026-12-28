import { digest } from "../graph/pack.mjs";
import { TakedownIntake } from "../src/takedown-intake.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { signIn, origin } from "./launchpad-fixture.mjs";

// Keep the account sessions, signed decisions and namespace authority
// together in the same private SQLite catalog used by the host under test.
export function takedownAccounts(db) {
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
  return { accounts, login };
}

const hash = text => digest(new TextEncoder().encode(text));

export async function intakeFor(f) {
  const { accounts, login } = takedownAccounts(f.db);
  const reporter = await login(), owner = await login();
  let operator = await login();
  const intake = new TakedownIntake(accounts, {
    key: actor => actor.slice(2), operator: actor => actor === operator.actor, ceiling: () => "private",
    goodStanding: () => true, objectOwner: () => owner.actor, pervasive: () => hash("pervasive"),
    disputeEvidence: (actor, id, data, ground) => actor === owner.actor && ground === "takedown" &&
      [hash("proof"), hash("appeal")].includes(data),
    newEvidence: (caseId, proof) => proof === hash("appeal"),
    publicText: text => text === "reviewed", reconsider: () => hash("restored"),
    subject: target => ({ ...target, proof: hash("subject"), classification: "private" }),
    assess: () => ({ matter: hash("case"), grounds: hash("grounds"), tier: "statement", credible: true, classification: "private" }),
  });
  return async function report(id, scope = "object") {
    const namespace = scope === "object" ? null : f.query.namespace;
    const { id: filing } = await intake.file(reporter.request(), await reporter.sign("request-takedown", {
      type: scope === "namespace-resolution" ? "T1" : "T4", targets: [{ scope, id, namespace }],
      reason: "Private report", evidence: [],
    }));
    let prior = null;
    const decide = async (state, rationale) => {
      const signed = await operator.sign("decide-takedown", {
        filing, item: 0, prior, state, rationale, reason: "Private decision",
      });
      prior = (await intake.decide(operator.request(), signed)).id;
    };
    async function counter() {
      const decision = prior;
      async function act(user, action, details) {
        const signed = await user.sign("review-takedown", { decision, prior, action, details });
        prior = (await intake.review(user.request(), signed)).id;
      }
      await act(operator, "send", {});
      await act(owner, "counter", { evidence: hash("proof") });
      return act;
    }
    return {
      suspend: () => decide("suspended", "abusive-content"),
      clear: () => decide("clear", "not-substantiated"),
      async temporaryLift() {
        const act = await counter();
        await act(owner, "request-lift", { reason: "Wrong target" });
        await act(operator, "decide-lift", { approve: true, reason: "Pending review" });
      },
      async appeal() {
        const act = await counter();
        await act(operator, "screen", { accepted: false, rationale: "reviewed" });
        await act(owner, "appeal", { evidence: hash("appeal") });
        await act(operator, "screen", { accepted: true, rationale: "reviewed" });
        return async () => {
          operator = await login(operator.pair);
          await act(operator, "decide", { outcome: "restore", rationale: "reviewed" });
        };
      },
    };
  };
}
