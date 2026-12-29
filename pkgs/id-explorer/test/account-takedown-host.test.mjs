// Oracles: the signed report and decision IDs, the independent serving
// policy, and separate queue / owner / unrelated account views.
import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { createTakedownHost } from "../src/account-takedown-host.mjs";
import { reviewPath, takedownTransport } from "../src/account-takedown-transport.mjs";
import { formPacket } from "../src/takedown-form.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { origin } from "./launchpad-fixture.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { takedownAccounts } from "./takedown-accounts.mjs";

const proof = n => digest(Uint8Array.of(n));

async function catalog(t) {
  const db = catalogDb();
  t.after(db.close);
  const { accounts, login } = takedownAccounts(db);
  const reporter = await login(), operator = await login(), owner = await login();
  const pins = new Map();
  for (const user of [reporter, operator, owner]) {
    const key = await crypto.subtle.exportKey("raw", user.pair.publicKey);
    pins.set(user.actor, Buffer.from(key).toString("hex"));
  }
  const roles = new Set([operator.actor]);
  const trust = {
    key: actor => pins.get(actor), ceiling: actor => pins.has(actor) ? "private" : "public",
    operator: actor => roles.has(actor), goodStanding: actor => actor === reporter.actor,
    subject: item => item.id === proof(5) && { ...item, proof: proof(3), classification: "public" },
    evidence: () => null, objectOwner: item => item.id === proof(5) && owner.actor,
    assess: () => ({ matter: proof(40), grounds: proof(41), classification: "internal",
      tier: "statement", credible: true }), reconsider: () => null,
  };
  const host = createTakedownHost(accounts, { origin, trust, admit: actor => pins.has(actor) });
  function send(user, path, options) {
    const cookie = user?.request().headers.get("cookie") ?? "";
    return host.handle(new Request(origin + path, { ...options, headers: { cookie, origin, ...options.headers } }));
  }
  for (const user of [reporter, operator, owner]) {
    const primary = await accounts.namespaces.primary(user.actor);
    user.principal = () => ({ actor: user.actor, namespace: primary.genesis.id, era: primary.proof.id });
    user.client = takedownTransport(user.principal, (path, options) => send(user, path, options));
  }
  const data = new FormData();
  for (const [name, value] of Object.entries({ type: "T4", track: "general", reason: "Private allegation",
    scope: "object", target: proof(5) })) data.append(name, value);
  const packet = await formPacket("/takedown", data, {
    principal: reporter.principal, sign: event => signControl(reporter.pair.privateKey, event),
  });
  return { reporter, operator, owner, host, roles, packet, accounts, send, trust };
}

test("account host routes a signed form through review, local enforcement and a manual owner notice", async t => {
  const { reporter, operator, owner, host, roles, packet } = await catalog(t);
  const { call } = operator.client;
  await assert.rejects(reporter.client.submit("/dmca", packet));
  const filing = await reporter.client.submit("/takedown", packet);
  assert.deepEqual(await reporter.client.submit("/takedown", packet), filing);
  assert.equal(host.policy.inspect({ target: proof(5) }).takedowns[0].state, "annotated");
  await assert.rejects(reporter.client.call("queue"));
  const [item] = await call("queue");
  assert.equal(item.accuser, reporter.actor);
  assert.equal(item.filings, 1);
  const inbox = await call("notifications", { owner: operator.actor, op: "inbox" });
  assert.equal(inbox[0].ref, filing.id);
  assert.equal(inbox[0].caseId, item.id);
  const { reports } = await call("reports", { id: item.id, page: { limit: 1 } });
  assert.deepEqual(reports[0].signed, packet.signed);
  const signed = await operator.sign("decide-takedown", { filing: filing.id, item: 0, state: "suspended",
    prior: null, rationale: "abusive-content", reason: "Private determination" });
  roles.clear();
  await assert.rejects(call("decide", signed));
  assert.equal(host.policy.inspect({ target: proof(5) }).eligible, true);
  roles.add(operator.actor);
  const decision = await call("decide", signed);
  assert.equal(host.policy.inspect({ target: proof(5) }).withheld, true);
  const [due] = await call("notices", { pending: true, bucket: "due" });
  assert.equal(due.decision, decision.id);
  assert.deepEqual(await owner.client.call("notices"), []);
  const deliver = await operator.sign("review-takedown", { decision: decision.id, prior: due.prior,
    action: "send", details: {} });
  const sent = await call("review", deliver);
  assert.deepEqual(await call("review", deliver), sent);
  assert.deepEqual(await call("notices", { pending: true }), []);
  assert.deepEqual(await reporter.client.call("notices"), []);
  const notices = await owner.client.call("notices");
  assert.equal(notices.length, 1);
  assert.equal(notices[0].sent, sent.id);
  assert.equal(notices[0].decision, decision.id);
  for (const secret of [reporter.actor, "Private determination", "Private allegation"])
    assert.equal(JSON.stringify(notices).includes(secret), false);
});

test("account host rejects unbound authority, switched sessions and out-of-scope requests", async t => {
  const { operator, reporter, host, send, packet, accounts, trust } = await catalog(t);
  assert.throws(() => createTakedownHost(accounts, { origin, trust: {}, admit: () => true }));
  const options = { method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ actor: operator.actor, op: "queue", value: {} }) };
  for (const [user, path, extra, status] of [
    [null, reviewPath, {}, 403], [reporter, reviewPath, {}, 403],
    [operator, reviewPath + "?operator=1", {}, 404], [operator, "/fixture", {}, 404],
    [operator, reviewPath, { headers: { ...options.headers, origin: "https://other.test" } }, 403],
    [operator, reviewPath, { headers: { "content-type": "text/plain" } }, 415],
    [operator, reviewPath, { body: "x".repeat(100001) }, 413],
    [operator, reviewPath, { body: "{" }, 400],
    [operator, reviewPath, { body: JSON.stringify({ ...JSON.parse(options.body), role: "admin" }) }, 400],
    [operator, "/takedown", { body: JSON.stringify(packet) }, 403],
  ]) {
    const response = await send(user, path, { ...options, ...extra });
    assert.equal(response.status, status);
    assert.match(response.headers.get("cache-control"), /no-store/);
    assert.deepEqual(await response.json(), { refused: true });
  }
  for (const name of ["receivePeerNotice", "recordSource", "publicLog", "constructor", "file"])
    await assert.rejects(operator.client.call(name));
  const refused = createTakedownHost(accounts, { origin, trust, admit: () => false });
  const cookie = operator.request().headers.get("cookie");
  const limit = await refused.handle(new Request(origin + reviewPath,
    { ...options, headers: { ...options.headers, origin, cookie } }));
  assert.equal(limit.status, 429);
  const session = await accounts.sessionInfo(reporter.request());
  assert.ok(accounts.links.join(reporter.actor, operator.actor));
  assert.ok(accounts.links.choose(session.sessionHash, reporter.actor, operator.actor));
  assert.equal((await send(reporter, reviewPath, options)).status, 403);
  assert.deepEqual(await operator.client.call("queue"), []);
  assert.equal(host.policy.inspect({ target: proof(5) }).takedowns.length, 0);
});
