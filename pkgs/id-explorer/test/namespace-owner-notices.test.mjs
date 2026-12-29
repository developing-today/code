import assert from "node:assert/strict";
import test from "node:test";
import { AccountNotifications } from "../src/account-notifications.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { day, group, ownerFixture, proof } from "./namespace-owner-fixture.mjs";

const denied = { refused: true };

test("workerd oracle: only the screened owner sees the live evidence deadline, never the reporter or filing", async t => {
  const { owner, reporter, admin, act, file, screen, scope, notify, send, restart } = await ownerFixture(t);
  await screen((await file()).caseId, false);
  const { caseId } = await file();
  assert.deepEqual(await notify(owner, "inbox"), []);
  const accepted = await screen(caseId);
  const [first] = await notify(owner, "inbox");
  assert.deepEqual(first, { id: first.id, ref: accepted.id, kind: "namespace-dispute",
    at: accepted.deadline - 14 * day, read: false, destination: "namespace-owner",
    namespace: scope.namespace, name: "Maple", reason: "screen", deadline: accepted.deadline });
  const { id } = first;
  for (const who of [admin, reporter]) {
    assert.deepEqual(await notify(who, "inbox"), []);
    assert.deepEqual(await notify(who, "resolve", { id }), denied);
    assert.deepEqual(await notify(who, "mark", { id, read: true }), denied);
  }
  assert.deepEqual(await notify(admin, "priority"), []);
  assert.deepEqual(await notify(reporter, "inbox", { owner: owner.actor }), denied);
  assert.deepEqual(await send(owner, "notify", { owner: owner.actor, op: "inbox" }, "https://other.test"), denied);
  await notify(owner, "mark", { id, read: true });
  const extension = await act(admin, "extend", { caseId, rationale: "Reviewed" });
  assert.equal(extension.deadline, first.deadline + 14 * day);
  assert.deepEqual(await send(admin, "status"), { events: 2, pending: 0 });
  await restart();
  const [last] = await notify(owner, "inbox", { limit: 1 });
  assert.equal(last.reason, "extend");
  assert.equal(last.ref, extension.id);
  assert.equal(last.read, false);
  assert.deepEqual(await notify(owner, "inbox", { before: last.id }),
    [{ ...first, deadline: extension.deadline, read: true }]);
  const rows = await notify(owner, "inbox");
  for (const secret of [reporter.actor, admin.actor, caseId, proof(3), "Reviewed", "abuse"])
    assert.equal(JSON.stringify(rows).includes(secret), false);
  await send(admin, "restrict", owner.actor);
  assert.deepEqual(await notify(owner, "inbox"), []);
  assert.deepEqual(await notify(owner, "resolve", { id }), denied);
  assert.deepEqual(await notify(owner, "inbox", { before: last.id }), denied);
  assert.deepEqual(await notify(owner, "mark", { id, read: false }), denied);
  await send(admin, "restrict", null);
  await act(admin, "emergency", { caseId, full: true, rationale: "Reviewed" });
  assert.deepEqual(await notify(owner, "inbox"), []);
  await act(admin, "emergency", { caseId, full: false, rationale: "Reviewed" });
  assert.equal((await notify(owner, "resolve", { id })).read, true);
});

test("workerd oracle: group access uses live membership, personal read marks and the original era", async t => {
  const { owner, reporter, admin, file, screen, notify, act, send, advance } = await ownerFixture(t);
  const proposal = await act(owner, "offer", { recipient: group });
  await send(admin, "members", [reporter.actor, owner.actor]);
  await act(reporter, "accept", { offer: proposal.id });
  const { caseId } = await file();
  await screen(caseId);
  const [notice] = await notify(owner, "inbox");
  const { id } = notice;
  await notify(owner, "mark", { id, read: true });
  assert.equal((await notify(owner, "resolve", { id })).read, true);
  assert.deepEqual(await notify(reporter, "inbox"), [notice]);
  await send(admin, "members", [reporter.actor]);
  assert.deepEqual(await notify(owner, "inbox"), []);
  assert.deepEqual(await notify(owner, "resolve", { id }), denied);
  assert.deepEqual(await notify(owner, "mark", { id, read: false }), denied);
  await advance(14 * day + 1000);
  await act(admin, "decide", { caseId, rationale: "Reviewed", remedies: [{ kind: "dismiss" }] });
  assert.equal((await notify(reporter, "resolve", { id })).deadline, null);
  const sale = await act(reporter, "offer", { recipient: owner.actor });
  await act(owner, "accept", { offer: sale.id });
  assert.deepEqual(await notify(reporter, "inbox"), []);
  assert.deepEqual(await notify(owner, "inbox"), []);
  const back = await act(owner, "offer", { recipient: group });
  await act(reporter, "accept", { offer: back.id });
  assert.deepEqual(await notify(reporter, "resolve", { id }), denied);
});

test("workerd oracle: dormancy and claim requests never change ownership until signed approval", async t => {
  const { owner, reporter, admin, notify, act, send, advance } = await ownerFixture(t);
  await advance(91 * day);
  const { detection } = await act(admin, "detect", {});
  await advance(367 * day);
  const { notice } = await act(admin, "notice", { detection });
  const { request } = await act(reporter, "request-claim", {});
  const rows = await notify(owner, "inbox");
  assert.deepEqual(rows.map(r => [r.reason, r.ref]), [
    ["request-claim", request], ["notice", notice], ["detect", detection],
  ]);
  assert.equal(JSON.stringify(rows).includes(reporter.actor), false);
  assert.deepEqual(await notify(reporter, "inbox"), []);
  assert.deepEqual(await send(admin, "status"), { events: 3, pending: 0 });
  await act(owner, "approve-claim", { request });
  assert.deepEqual(await notify(owner, "resolve", { id: rows[0].id }), denied);
  assert.deepEqual(await notify(reporter, "inbox"), []);
});

test("SQLite oracle: legacy inbox upgrades in bounded pages, retries are idempotent and failed pages roll back", t => {
  const db = catalogDb();
  t.after(() => db.close());
  const accounts = new PublisherAccounts(db);
  const { sql } = accounts.namespaces;
  sql(`CREATE TABLE notification_events(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, ref TEXT NOT NULL, kind TEXT NOT NULL,
    classification TEXT NOT NULL, at INTEGER NOT NULL, actor TEXT, thread TEXT, chatroom TEXT)`);
  sql("INSERT INTO notification_events VALUES(1,?,?,'activity','public',1,NULL,NULL,NULL)", proof(1), proof(2));
  new NamespaceControl(accounts.namespaces, {});
  const inbox = new AccountNotifications(accounts, {});
  const recipient = "u-" + "a".repeat(64), namespace = proof(3), era = proof(4);
  // Synthetic rows stand in for already committed legacy commands. The
  // workerd tests above issue actual signed commands through the catalog.
  for (let i = 5; i < 41; i++) {
    const ref = proof(i);
    sql("INSERT INTO namespace_controls(id,namespace,actor,nonce,signed,receipt) VALUES(?,?,?,?,?,?)",
      ref, namespace, recipient, String(i), JSON.stringify({ event: { era, operation: "detect" } }),
      JSON.stringify({ event: { classification: "public" } }));
    sql(`INSERT INTO namespace_dormancy VALUES(?,?,?,?,?,'maple','public','unused',1,2,3,0,0,NULL,'{}')`,
      i, ref, namespace, era, recipient);
    sql("INSERT INTO namespace_dormancy_notices VALUES(?,?,?,'detect',?,NULL)", ref, ref, recipient, i);
  }
  const count = () => sql("SELECT count(*) AS n FROM notification_events")[0].n;
  sql(`CREATE TRIGGER fail_notice BEFORE INSERT ON notification_events WHEN NEW.at=12
    BEGIN SELECT RAISE(ABORT,'interrupted'); END`);
  assert.throws(() => inbox.deliverPending(), /interrupted/);
  assert.equal(count(), 1);
  sql("DROP TRIGGER fail_notice");
  assert.equal(inbox.deliverPending(), 32);
  assert.equal(count(), 33);
  assert.equal(inbox.deliverPending(), 4);
  sql("UPDATE namespace_dormancy_notices SET delivered=NULL WHERE event_id=?", proof(5));
  assert.equal(new AccountNotifications(accounts, {}).deliverPending(), 1);
  assert.equal(inbox.deliverPending(), 0);
  assert.equal(count(), 37);
  assert.equal(sql("SELECT recipient FROM notification_events WHERE seq=1")[0].recipient, null);
});
