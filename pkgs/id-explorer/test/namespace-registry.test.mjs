// Oracles: canonical graph descriptor and immutable authority record, plus
// SQLite constraints for the stable ID and primary namespace lifecycle.
import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { NamespaceAuthority, operatorAuthority, operatorClaim, primaryGenesis, verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { NAME_TABLES, resolveName, namesOf } from "../src/graph-names.mjs";
import { catalogDb } from "./catalog-db.mjs";

const account = n => "u-" + n.toString(16).padStart(64, "0");
const check = (valid, message) => { if (!valid) throw new Error(message); };

test("primary namespaces converge under racing enrollment and survive restart", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  await assert.rejects(authority.primary(account(0)), /account/);
  const contenders = await Promise.all(Array.from({ length: 20 }, (_, i) =>
    authority.primary(account(1 + (i % 5)))));
  const restarted = new NamespaceAuthority(storage);
  const ids = new Set(), homes = new Set();
  for (const { genesis, proof, claim } of contenders) {
    const { actor, home } = claim.event;
    const saved = await restarted.primary(actor);
    ids.add(genesis.id);
    homes.add(home);
    assert.deepEqual(saved, { genesis, proof, claim });
    assert.equal(descriptor(genesis.file), genesis.id);
    assert.equal(digest(genesis.bytes), genesis.file.hash);
    assert.equal(genesis.id, primaryGenesis(home, actor).id);
    assert.equal(claim.event.namespace, genesis.id);
    assert.equal(claim.event.claimClass, "primary");
  }
  assert.equal(ids.size, 5);
  assert.equal(homes.size, 1);
  assert.equal(storage.sql.exec("SELECT * FROM primary_namespaces").toArray().length, 5);
  assert.throws(() => storage.sql.exec("UPDATE primary_namespaces SET actor=?", account(40)), /permanent/);
  assert.throws(() => storage.sql.exec("DELETE FROM primary_namespaces"), /permanent/);
});

test("a different account authority or changed claim never validates", async t => {
  const one = catalogDb(), two = catalogDb();
  t.after(one.close);
  t.after(two.close);
  const a = await new NamespaceAuthority(one).primary(account(1));
  const b = await new NamespaceAuthority(two).primary(account(1));
  assert.notEqual(a.genesis.id, b.genesis.id);
  const trusted = a.claim.event.home;
  assert.ok(await verifyPrimaryClaim(a.claim, trusted));
  assert.equal(await verifyPrimaryClaim(b.claim, trusted), false);
  for (const bad of [{ actor: account(2) }, { raw: "renamed" }, { normalized: "renamed" },
    { namespace: b.genesis.id }, { claimClass: "verified" }, { timestamp: a.claim.event.timestamp + 1 }]) {
    assert.equal(await verifyPrimaryClaim({ ...a.claim, event: { ...a.claim.event, ...bad } }, trusted), false);
  }
  assert.equal(await verifyPrimaryClaim({ ...a.claim, receipt: b.claim.receipt }, trusted), false);
});

test("a partial restore cannot create divergent homes or permanently store a broken receipt", async t => {
  // Oracle: the first immutable primary pins the original home. No second
  // enrollment succeeds until the exact signing material has been restored.
  const storage = catalogDb(), other = catalogDb();
  t.after(storage.close);
  t.after(other.close);
  const authority = new NamespaceAuthority(storage);
  const original = await authority.primary(account(1));
  await new NamespaceAuthority(other).primary(account(1));
  const signer = db => db.sql.exec("SELECT home,secret FROM namespace_signer").toArray()[0];
  const saved = signer(storage), foreign = signer(other);
  storage.sql.exec("DELETE FROM namespace_signer");
  const restarted = new NamespaceAuthority(storage);
  await assert.rejects(restarted.primary(account(2)), /original namespace signer/);
  assert.equal(signer(storage), undefined);
  storage.sql.exec("INSERT INTO namespace_signer VALUES(1,?,?)", foreign.home, foreign.secret);
  await assert.rejects(restarted.primary(account(2)), /original namespace signer/);
  storage.sql.exec("UPDATE namespace_signer SET home=?", saved.home);
  await assert.rejects(restarted.primary(account(2)), /Invalid namespace signer/);
  assert.deepEqual(storage.sql.exec("SELECT actor FROM primary_namespaces").toArray(), [{ actor: account(1) }]);
  storage.sql.exec("UPDATE namespace_signer SET secret=?", saved.secret);
  assert.deepEqual(await restarted.primary(account(1)), original);
  assert.equal((await restarted.primary(account(2))).claim.event.home, saved.home);
});

test("a projected spelling or owner change preserves ID lookup and private rows stay hidden", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const query = (sql, ...args) => storage.sql.exec(sql, ...args).toArray();
  for (const ddl of NAME_TABLES) query(ddl);
  const db = { prepare: sql => ({ bind: (...args) => {
    // Durable-Object SQLite test shim. D1 uses numbered parameters.
    const values = [];
    const plain = sql.replace(/\?(\d+)/g, (_, i) => { values.push(args[Number(i) - 1]); return "?"; });
    return { first: () => query(plain, ...values)[0], all: () => ({ results: query(plain, ...values) }) };
  } }) };
  // Feed a separate non-primary claim projection, as the named-claim slice will do.
  const id = digest(new Uint8Array([1])), target = digest(new Uint8Array([2]));
  query("INSERT INTO graph_namespaces VALUES(?,?,?,?,?,'standard',?,1,'public')",
    id, account(1), "a".repeat(64), "Old", "old", digest(new Uint8Array([3])));
  query("INSERT INTO graph_names(namespace,path,version,rank,target,created) VALUES(?,'art','','',?,1)", id, target);
  const resolve = () => resolveName(db, id + "/art", null, { check });
  for (let i = 2; i <= 40; i++) {
    query("UPDATE graph_namespaces SET raw=?, normalized=?, owner=? WHERE id=?", "Art" + i, "art" + i, account(i), id);
    const result = await resolve();
    assert.deepEqual([result.namespaceId, result.name, result.target], [id, "Art" + i + "/art", target]);
  }
  // Even a conflicting projected spelling cannot redirect a literal ID.
  query("INSERT INTO graph_namespaces VALUES(?,?,?,?,?,'standard',?,1,'public')",
    target, account(41), "a".repeat(64), id, id, digest(new Uint8Array([4])));
  assert.equal((await resolve()).namespaceId, id);
  assert.throws(() => query("UPDATE graph_namespaces SET id=?", target), /immutable/);
  assert.throws(() => query("DELETE FROM graph_namespaces"), /reused/);
  query("UPDATE graph_namespaces SET visibility='private'");
  await assert.rejects(resolve(), /Unknown/);
  assert.deepEqual((await namesOf(db, target, 10, 999)).items, []);
});

test("only the configured ledger identity receives the operator's persistent catalog root", async t => {
  // Oracle: the authenticated session and the private catalog DO return
  // byte-identical evidence. A wrong unit, authority, path or actor fails.
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  const unit = "arcade", authorityKey = "a".repeat(64);
  const unitHash = digest(new TextEncoder().encode('id.ledger/unit/v1\n"arcade"')).split(".").at(-1);
  const path = "ledger/" + unitHash + "/8";
  const env = { LEDGER_UNITS: { arcade: { operator: account(3).slice(2), authority: authorityKey } } };
  const accountStore = {
    idFromName: name => name,
    get(name) {
      assert.equal(name, "catalog");
      return { fetch: (url, init) => operatorClaim(new Request(url, init), env, authority) };
    },
  };
  const options = { accountStore, unit, authorityKey };
  const service = operatorAuthority(options, path);
  assert.deepEqual(await service.primary(account(3)), await authority.primary(account(3)));
  assert.equal(operatorAuthority(options, "ledger/" + "a".repeat(64) + "/9"), null);
  assert.equal(operatorAuthority(options, "other/file"), null);
  assert.equal(operatorAuthority({ ...options, unit: "other" }, path), null);
  await assert.rejects(service.primary(account(1)), /unavailable/);
  await assert.rejects(operatorAuthority({ ...options, authorityKey: "b".repeat(64) }, path).primary(account(3)),
    /unavailable/);
});
