import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { backfillLegacyPrimary, backfillPrimaryNamespaces } from "../src/namespace-backfill.mjs";
import { verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { origin, worker } from "./launchpad-fixture.mjs";

const account = n => "u-" + n.toString(16).padStart(64, "0");
const receipts = accounts => accounts.sql("SELECT actor,id,claim_id,claim FROM primary_namespaces ORDER BY actor");

test("bounded private enrollment uses only proven accounts and resumes across restarts", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const { sql } = accounts;
  const { claim } = await accounts.namespaces.primary(account(1));
  sql("INSERT INTO passkeys(credential,publisher) VALUES('one',?),('two',?),('invalid','bad')", account(1), account(2));
  accounts.links.google("opaque", () => account(3));
  assert.ok(accounts.links.join(account(3), account(4)));
  sql("INSERT INTO id_links VALUES(?,?)", account(8), account(9)); // not reciprocal
  sql("CREATE TABLE publisher_tokens(token_hash TEXT PRIMARY KEY,actor TEXT NOT NULL)");
  sql("INSERT INTO publisher_tokens VALUES('token',?)", account(5));
  sql("INSERT INTO web_sessions VALUES('live',?,?),('expired',?,0),('guest',?,?)",
    account(6), Date.now() + 60000, account(7), account(0), Date.now() + 60000);
  sql("INSERT INTO active_ids VALUES('live',?)", account(10));
  sql("INSERT INTO google_emails VALUES(?,'metadata@example.invalid',1,0)", account(11));
  for (const limit of [0, 1.5, 33]) await assert.rejects(backfillPrimaryNamespaces(accounts, limit), RangeError);
  let scanned = 0;
  for (let i = 0; i < 20; i++) {
    const page = await backfillPrimaryNamespaces(new PublisherAccounts(storage), 1);
    assert.deepEqual(Object.keys(page).sort(), ["done", "scanned"]);
    assert.equal(page.scanned, 1);
    scanned += page.scanned;
    if (page.done) break;
  }
  assert.equal(scanned, 11);
  const rows = receipts(accounts);
  assert.deepEqual(rows.map(r => r.actor), [1, 2, 3, 4, 5, 6].map(account));
  assert.deepEqual(JSON.parse(rows[0].claim), claim);
  for (const row of rows) assert.ok(await verifyPrimaryClaim(JSON.parse(row.claim), claim.event.home));
  assert.deepEqual(await backfillPrimaryNamespaces(accounts), { scanned: 0, done: true });
  assert.deepEqual(receipts(accounts), rows);
  assert.equal(sql("SELECT count(*) AS n FROM web_sessions")[0].n, 3);
});

test("a failed page never provisions a signer or skips an account during retry and concurrent enrollment", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  accounts.sql("INSERT INTO passkeys(credential,publisher) VALUES('one',?),('two',?)", account(1), account(2));
  await assert.rejects(backfillPrimaryNamespaces(accounts), /existing namespace signer/);
  assert.deepEqual(accounts.sql("SELECT 1 FROM namespace_signer"), []);
  await accounts.namespaces.primary(account(3));
  const primary = accounts.namespaces.primary.bind(accounts.namespaces);
  accounts.namespaces.primary = actor => {
    if (actor === account(2)) throw new Error("interrupted");
    return primary(actor);
  };
  await assert.rejects(backfillPrimaryNamespaces(accounts), /interrupted/);
  const first = receipts(accounts)[0];
  assert.equal(first.actor, account(1));
  const restarted = new PublisherAccounts(storage);
  const [, , direct] = await Promise.all([
    backfillPrimaryNamespaces(restarted, 1), backfillPrimaryNamespaces(restarted, 2),
    restarted.namespaces.primary(account(2)),
  ]);
  assert.deepEqual(await backfillPrimaryNamespaces(restarted), { scanned: 0, done: true });
  const rows = receipts(restarted);
  assert.deepEqual(rows.map(r => r.actor), [1, 2, 3].map(account));
  assert.deepEqual(rows[0], first);
  assert.equal(rows[1].id, direct.genesis.id);
  assert.equal(rows[1].claim_id, direct.proof.id);
});

test("legacy public bindings migrate one owner at a time and preserve history and classification on retry", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const seed = await accounts.namespaces.primary(account(3));
  const mf = await worker(t), db = await mf.getD1Database("GRAPH");
  const read = async (name, extra = {}) => {
    const res = await mf.dispatchFetch(origin + "/try/graph/api?" + new URLSearchParams({ name, ...extra }));
    assert.equal(res.status, 200);
    return res.json();
  };
  const old = account(1) + "/art";
  // Initialize the real named graph tables before injecting pre-registry rows.
  assert.equal((await mf.dispatchFetch(origin + "/try/graph/api?name=" + old)).status, 404);
  const insert = (actor, n) => db.prepare("INSERT INTO graph_names(namespace,path,version,rank,target,created) VALUES(?,'art','','',?,?)")
    .bind(actor, digest(new Uint8Array([n])), n);
  await db.batch([insert(account(1), 1), insert(account(2), 2), insert(account(1), 3)]);
  const before = await read(old, { history: "1" });
  const env = { GRAPH: db };
  await assert.rejects(backfillLegacyPrimary(accounts, {
    ...env, GRAPH_SHARDS: { shards: [{ binding: "GRAPH", state: "frozen" }] },
  }), /frozen/);
  assert.equal(receipts(accounts).length, 1);
  await db.prepare("CREATE TRIGGER interrupt_move BEFORE UPDATE ON graph_names BEGIN SELECT RAISE(ABORT,'interrupted'); END").run();
  await assert.rejects(backfillLegacyPrimary(accounts, env), /interrupted/);
  const saved = receipts(accounts)[0];
  assert.equal(saved.actor, account(1));
  assert.equal((await db.prepare("SELECT count(*) AS n FROM graph_namespaces").first()).n, 0);
  assert.deepEqual(await read(old, { history: "1" }), before);
  await db.prepare("DROP TRIGGER interrupt_move").run();
  assert.deepEqual(await backfillLegacyPrimary(new PublisherAccounts(storage), env), { done: false });
  const stable = saved.id + "/art";
  const after = await read(stable, { history: "1" });
  assert.deepEqual(after.items.map(({ seq, name, target, created }) => ({ seq, name, target, created })),
    before.items.map(({ seq, name, target, created }) => ({ seq, name, target, created })));
  assert.deepEqual(await read(stable), await read(old));
  assert.equal((await read(stable)).claimId, saved.claim_id);
  assert.equal((await read(account(2) + "/art")).namespaceId, undefined);
  assert.deepEqual(await backfillLegacyPrimary(accounts, env), { done: true });
  assert.deepEqual(await backfillLegacyPrimary(accounts, env), { done: true });
  const projections = await db.prepare("SELECT owner,visibility FROM graph_namespaces ORDER BY owner").all();
  assert.deepEqual(projections.results, [1, 2].map(n => ({ owner: account(n), visibility: "unlisted" })));
  assert.equal(await db.prepare("SELECT 1 FROM objects WHERE actor=?").bind(seed.claim.event.actor).first(), null);
  assert.deepEqual(receipts(accounts)[0], saved);
});
