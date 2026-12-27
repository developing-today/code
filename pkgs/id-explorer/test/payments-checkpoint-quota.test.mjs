import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { bindName, CHECKPOINT_RANK, MAX_BINDINGS, resolveName } from "../src/graph-names.mjs";
import { NamespaceAuthority, operatorClaim } from "../src/namespace-registry.mjs";
import { CHECKPOINTS_PER_HOUR, publishCheckpoint } from "../src/payments/checkpoints.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { makeD1Adapter, makeR2Mock, makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

function graphDb(sqlite) {
  const d1 = makeD1Adapter(sqlite);
  // Node SQLite treats ?1 as a named parameter. Mirror D1's numbered
  // positional binding rules for repeated and out-of-order arguments.
  return { ...d1, prepare(sql) {
    const order = [];
    const plain = sql.replace(/\?(\d+)/g, (_, n) => { order.push(Number(n) - 1); return "?"; });
    if (!order.length) return d1.prepare(sql);
    return { bind: (...args) => d1.prepare(plain).bind(...order.map(i => args[i])) };
  } };
}

test("oracle: signed checkpoints progress past a full namespace, retry exactly and recover per currency", async t => {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const sqlite = new DatabaseSync(":memory:"), catalog = catalogDb();
  t.after(() => { sqlite.close(); catalog.close(); });
  const authority = new NamespaceAuthority(catalog), db = graphDb(sqlite);
  const [key, operator, issuer] = await Promise.all([signer(), signer(), signer()]);
  const policy = { issuer: issuer.id, operator: operator.id, authority: key.id };
  const env = {
    LEDGER_UNITS: { alpha: policy, beta: policy },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", key.key)),
    LEDGER: { idFromName: id => id }, GRAPH: db, GRAPH_BLOBS: makeR2Mock(),
    STORE: {
      idFromName: name => name,
      get(name) {
        assert.equal(name, "catalog");
        return { fetch: (url, init) => operatorClaim(new Request(url, init), env, authority) };
      },
    },
  };
  const ledger = async unit => {
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = unit;
    ctx.storage.getAlarm = async () => null;
    ctx.storage.setAlarm = async () => {};
    const object = new CurrencyLedger(ctx, env);
    await object.open(unit);
    return object;
  };
  const alpha = await ledger("alpha"), beta = await ledger("beta");
  const issue = async object => {
    const mint = await proposal(object.unit, "entry-" + object.tip().count, [{
      kind: "issuance", from: "issuance", to: operator.id, amount: "1",
      actor: { mode: "direct", signer: issuer.id, principal: issuer.id },
    }], [issuer]);
    assert.equal((await object.submit(mint)).status, "settled");
  };
  const check = (ok, reason) => { if (!ok) throw Error(reason); };
  const actor = "u-" + operator.id;
  const name = (unit, count) => actor + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + count;
  const resolve = (unit, count) => resolveName(db, name(unit, count), null, { check });
  await issue(alpha);
  const first = await alpha.checkpoint();
  const { namespaceId, target } = first.binding;
  // Even a path that looks like a future service checkpoint costs an
  // ordinary row. A name's spelling never proves its authority.
  sqlite.prepare(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?)
    INSERT INTO graph_names(namespace,path,version,rank,target,created)
    SELECT ?, 'art/' || i,'','',?,1 FROM n`).run(MAX_BINDINGS - 1, namespaceId, target);
  const ordinary = (name, version) => bindName(db, { name, target, version }, actor, now,
    { authority, check, exists: id => sqlite.prepare("SELECT 1 FROM objects WHERE id=?").get(id) });
  await ordinary(name("beta", 3), "999");
  await assert.rejects(ordinary(name("alpha", 6), CHECKPOINT_RANK), /Expected a version/);
  await assert.rejects(ordinary(name("alpha", 6)), /name limit/);
  await assert.rejects(ordinary(first.binding.name, "1"), /immutable/);
  const published = [first];
  for (let i = 1; i < CHECKPOINTS_PER_HOUR; i++) {
    await issue(alpha);
    published.push(await alpha.checkpoint());
  }
  // No duplicate, even if the writer lost the response at saturation.
  assert.deepEqual(await publishCheckpoint(env, "alpha", first), first.binding);
  const forged = { ...first, record: { ...first.record, count: first.record.count + 1 } };
  await assert.rejects(publishCheckpoint(env, "alpha", forged), /Untrusted/);
  await issue(alpha);
  await assert.rejects(alpha.checkpoint(), /budget exhausted/);
  const pending = alpha.load("pending");
  assert.equal(pending.record.previous, published.at(-1).binding.target);
  await issue(beta);
  const other = await beta.checkpoint();
  assert.equal(other.binding.namespaceId, namespaceId);
  assert.notEqual(other.binding.target, target);
  assert.equal((await resolve("beta", other.record.count)).target, other.binding.target);
  // The pending checkpoint has its original timestamp and bytes. A later
  // tip can advance without erasing that checkpoint or its predecessor.
  await issue(alpha);
  now += 3_599_999;
  await assert.rejects(alpha.checkpoint(), /budget exhausted/);
  assert.deepEqual(alpha.load("pending"), pending);
  now += 1;
  await alpha.alarm();
  assert.equal(alpha.load("pending"), null);
  const recovered = await resolve("alpha", pending.record.count);
  assert.equal(recovered.created, now);
  const latest = await alpha.checkpoint();
  assert.equal(latest.record.previous, recovered.target);
  assert.equal(latest.record.count, alpha.tip().count);
  published.push({ ...pending, binding: recovered }, latest, other);
  for (const { record, signature, binding } of published) {
    const current = await resolve(record.unit, record.count);
    assert.equal(current.target, binding.target);
    const { data } = sqlite.prepare("SELECT b.data FROM objects o JOIN blobs b ON b.hash=o.hash WHERE o.id=?")
      .get(current.target);
    assert.equal(new TextDecoder().decode(data), JSON.stringify({ record, signature }));
  }
  const conflict = { ...first.record, at: now };
  await assert.rejects(publishCheckpoint(env, "alpha", { record: conflict,
    signature: await sign(key.key, "checkpoint", conflict) }), /Conflicting/);
  await assert.rejects(ordinary(actor + "/still-full"), /name limit/);
  assert.equal(sqlite.prepare("SELECT count(*) AS n FROM graph_names").get().n, MAX_BINDINGS + published.length);
});
