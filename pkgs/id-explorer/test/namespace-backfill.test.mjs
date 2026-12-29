import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { backfillLegacyPrimary, backfillPrimaryNamespaces, inventoryPrimaryNamespaces, scanPrimaryEvidence, checkPrimaryPage } from "../src/namespace-backfill.mjs";
import { graphRecord, primaryGenesis, verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { origin, worker } from "./launchpad-fixture.mjs";

const account = n => "u-" + n.toString(16).padStart(64, "0");
const receipts = accounts => accounts.sql("SELECT actor,id,claim_id,claim FROM primary_namespaces ORDER BY actor");

test("private inventory counts distinct retained accounts without a signer, writes or checkpoints", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const { sql } = accounts;
  const readOnly = { sql(query, ...args) {
    assert.match(query, /^SELECT /);
    if (query.includes("namespace_signer")) assert.match(query, /^SELECT home FROM namespace_signer /);
    return sql(query, ...args);
  } };
  const empty = { complete: true, homeAvailable: false, scanned: 0, eligibleRows: 0,
    uniqueAccounts: 0, verified: 0, missing: 0, invalid: 0, unverified: 0 };
  for (const limit of [0, 1.5, 33]) await assert.rejects(inventoryPrimaryNamespaces(readOnly, limit), RangeError);
  assert.deepEqual(await inventoryPrimaryNamespaces(readOnly), empty);
  sql("INSERT INTO passkeys(credential,publisher) VALUES('one',?),('two',?),('bad','invalid')", account(1), account(2));
  accounts.links.google("opaque", () => account(1));
  sql("INSERT INTO id_links VALUES(?,?)", account(3), account(4));
  sql("INSERT INTO web_sessions VALUES('expired',?,0)", account(5));
  assert.deepEqual(await inventoryPrimaryNamespaces(readOnly, 1),
    { ...empty, complete: false, scanned: 4, eligibleRows: 2, uniqueAccounts: 1, missing: 1 });
  const expected = { ...empty, scanned: 6, eligibleRows: 3, uniqueAccounts: 2, missing: 2 };
  await assert.rejects(inventoryPrimaryNamespaces({ sql(query, ...args) {
    if (query.includes("FROM id_links")) throw new Error("interrupted");
    return readOnly.sql(query, ...args);
  } }), /interrupted/);
  assert.deepEqual(await inventoryPrimaryNamespaces(readOnly, 3), expected);
  assert.deepEqual(sql("SELECT 1 FROM namespace_signer"), []);
  assert.deepEqual(receipts(accounts), []);
  assert.deepEqual(sql("SELECT 1 FROM sqlite_master WHERE name='primary_backfill'"), []);
});

test("inventory verifies receipts against the existing home and fails closed on signer loss", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const { sql } = accounts;
  const { claim } = await accounts.namespaces.primary(account(1));
  sql("INSERT INTO passkeys(credential,publisher) VALUES('one',?),('two',?),('three',?)",
    account(1), account(2), account(3));
  // The graph IDs and genesis match a second account, but its signature does not.
  const actor = account(2), root = primaryGenesis(claim.event.home, actor);
  const forged = { ...claim, event: { ...claim.event, namespace: root.id, actor, raw: actor, normalized: actor } };
  sql("INSERT INTO primary_namespaces VALUES(?,?,?,?,?)",
    actor, root.id, root.bytes, graphRecord(forged).id, JSON.stringify(forged));
  const before = receipts(accounts);
  const expected = { complete: true, homeAvailable: true, scanned: 3, eligibleRows: 3,
    uniqueAccounts: 3, verified: 1, missing: 1, invalid: 1, unverified: 0 };
  assert.deepEqual(await inventoryPrimaryNamespaces(accounts), expected);
  const interrupted = inventoryPrimaryNamespaces(accounts);
  sql("DELETE FROM namespace_signer");
  await assert.rejects(interrupted, /home changed/);
  assert.deepEqual(await inventoryPrimaryNamespaces(accounts),
    { ...expected, homeAvailable: false, verified: 0, invalid: 0, unverified: 2 });
  assert.deepEqual(receipts(accounts), before);
  assert.deepEqual(sql("SELECT 1 FROM namespace_signer"), []);
});

test("bounded inspection reaches evidence past the sample, never sums distinct account counts or writes", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const { sql } = accounts;
  const read = { sql(query, ...args) {
    assert.match(query, /^SELECT /);
    assert.doesNotMatch(query, /secret/i);
    return sql(query, ...args);
  } };
  await assert.rejects(scanPrimaryEvidence(read, 33).next(), RangeError);
  assert.equal((await scanPrimaryEvidence(read).next()).value.complete, true);
  await accounts.namespaces.primary(account(1));
  // Each account has a unique passkey enrollment. Multiple direct issuer
  // tokens can, however, belong to the same publisher.
  sql("CREATE TABLE publisher_tokens(token_hash TEXT PRIMARY KEY,actor TEXT NOT NULL)");
  for (let n = 0; n < 35; n++) {
    sql("INSERT INTO publisher_tokens VALUES(?,?)", "token" + n, account(n < 34 ? 1 : 2));
  }
  sql("INSERT INTO web_sessions VALUES('expired',?,0)", account(3));
  const sample = await inventoryPrimaryNamespaces(read, 32);
  assert.equal(sample.uniqueAccounts, 1);
  assert.equal(sample.complete, false);
  assert.equal(sample.missing, 0);
  const walk = scanPrimaryEvidence(read, 16);
  const first = (await walk.next()).value;
  assert.equal(first.scanned, 16);
  assert.equal(first.complete, false);
  first.verifiedRows = -1;
  // New rows lie outside the captured ranges. A fresh pass sees them.
  sql("INSERT INTO publisher_tokens VALUES('later',?)", account(4));
  const pages = [];
  for await (const counts of walk) pages.push(counts);
  assert.deepEqual(pages.map(c => c.scanned), [32, 35, 36]);
  assert.deepEqual(pages.at(-1), { complete: true, homeAvailable: true, scanned: 36,
    eligibleRows: 35, verifiedRows: 34, missingRows: 1, invalidRows: 0, unverifiedRows: 0 });
  let result;
  for await (const counts of scanPrimaryEvidence(read)) result = counts;
  assert.equal(result.missingRows, 2);
  assert.equal(receipts(accounts).length, 1);
  const interrupted = scanPrimaryEvidence(read, 2);
  await interrupted.next();
  sql("DELETE FROM namespace_signer");
  await assert.rejects(interrupted.next(), /home changed/);
});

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

test("verification pages pin the home and include primaries without surviving credentials", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const { sql } = accounts;
  await assert.rejects(checkPrimaryPage(accounts), /home changed/);
  for (let n = 1; n <= 17; n++) await accounts.namespaces.primary(account(n));
  const first = await checkPrimaryPage(accounts);
  assert.deepEqual(first.pages, [{ source: "primary_namespaces", cursor: 16, ceiling: 17 }]);
  assert.ok(!JSON.stringify(first).includes(account(1)));
  const last = await checkPrimaryPage(accounts, first);
  assert.deepEqual(last.pages, []);
  assert.equal(first.pages[0].cursor, 16);
  // Simulate a corrupt retained row in an isolated read-only adapter.
  const broken = { sql(query, ...args) {
    const rows = sql(query, ...args);
    if (query.includes("genesis,claim_id,claim") && args[0] === account(17)) rows[0].claim = "{}";
    return rows;
  } };
  await assert.rejects(checkPrimaryPage(broken, first), /Incomplete primary/);
  assert.equal(first.pages[0].cursor, 16);
  sql("DELETE FROM namespace_signer");
  await assert.rejects(checkPrimaryPage(accounts, first), /home changed/);
  assert.equal(receipts(accounts).length, 17);
});
