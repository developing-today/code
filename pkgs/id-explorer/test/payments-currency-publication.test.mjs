import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";
import { bindName, MAX_BINDINGS, nameHistory, resolveName } from "../src/graph-names.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { publishCurrency } from "../src/payments/publish-currency.mjs";
import { currencyPath, readCurrency, readCurrencySupply } from "../src/payments/read-currency.mjs";
import { sign } from "../src/payments/signing.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const check = (ok, why) => assert.ok(ok, why);

async function example(t) {
  const f = await purchaseFixture(t);
  const { env, policy, owner, buyer, catalog, names, registry, object } = f;
  const operator = owner.id, actor = "u-" + operator, platform = policy.currency, unit = policy.provisional;
  const { claim } = await names.primary(actor);
  const anchor = { operator, platform, namespace: policy.namespace, treasury: () => null,
    mayAppeal: (u, id) => u === unit && id === buyer.id };
  function restart() { env.CURRENCY_REGISTRY = new CurrencyRegistry(catalog, anchor); }
  async function control(action, by = owner) {
    const record = { namespace: policy.namespace, unit, action, previous: registry.head(unit).head,
      rationale: "case-01", at: Date.now() };
    return env.CURRENCY_REGISTRY.control({ record, signature: await sign(by.key, "currency-control", record),
      ...(action === "appeal" && { appellant: by.id }) });
  }
  const publish = limit => publishCurrency(catalog, env, unit, limit);
  const read = () => ({ operator, platform, unit, currency_id: registry.head(unit).id,
    registry_head: registry.head(unit).head, home: claim.event.home,
    resolveName: name => resolveName(env.GRAPH, name, null, { check }),
    readBlob: async id => (await object(id)).bytes });
  return { ...f, unit, actor, platform, publish, control, restart, read };
}

test("oracle: isolated workerd serves the exact signed pair and primary claim to an anonymous reader", async t => {
  const { env, catalog, platform, policy, registry, unit, read } = await example(t);
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true, write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = { cf: {}, workers: [{
    name: "currency-reader", modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
    serviceBindings: { STARTER: () => new Response("") },
    d1Databases: { GRAPH: "currency-publication" }, r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const destination = { ...env, GRAPH: await mf.getD1Database("GRAPH"), GRAPH_BLOBS: await mf.getR2Bucket("GRAPH_BLOBS") };
  async function get(query) {
    const response = await mf.dispatchFetch("https://id.test/try/graph/api?" + new URLSearchParams(query));
    assert.equal(response.status, 200);
    return response;
  }
  for (const label of [platform, unit]) {
    const { binding, pending } = await publishCurrency(catalog, destination, label);
    assert.equal(pending, false);
    const expected = registry.head(label);
    const proof = await readCurrency({ ...read(), unit: label, currency_id: expected.id, registry_head: expected.head,
      resolveName: async name => (await get({ name })).json(),
      readBlob: async blob => new Uint8Array(await (await get({ blob })).arrayBuffer()) });
    assert.deepEqual(proof.requested, expected);
    assert.equal(proof.name, binding.name);
    assert.equal(proof.claimId, binding.claimId);
    assert.equal(proof.published.provisional_policy, label === unit ? policy.id : null);
    assert.match(proof.name, /^u-[0-9a-f]{64}\/currency\/[0-9a-f]{64}$/);
  }
});

test("oracle: lost replies, ordinary names, parallel retries and quota cannot reorder registry history", async t => {
  const { unit, catalog, env, registry, names, buyer, actor, platform, publish, restart,
    control, read } = await example(t);
  const db = env.GRAPH, name = actor + "/" + currencyPath(unit);
  const root = await publishCurrency(catalog, env, platform);
  const ordinary = () => bindName(db, { name, version: "999", target: root.binding.target }, actor,
    Date.now(), { authority: names, check, exists: () => true });
  assert.equal((await ordinary()).currencyRegistry, undefined);
  await assert.rejects(readCurrency(read()));
  await assert.rejects(publish(9));
  const first = await publish();
  await assert.rejects(ordinary());
  const freeze = await control("freeze");
  let interrupted = false;
  const broken = { ...db, prepare(sql) {
    if (!sql.includes("INSERT INTO graph_names(")) return db.prepare(sql);
    return { bind(...params) { return { async first() {
      await db.prepare(sql).bind(...params).first();
      interrupted = true;
      throw Error("lost name response");
    } }; } };
  } };
  await assert.rejects(publishCurrency(catalog, { ...env, GRAPH: broken }, unit), /lost name response/);
  assert.equal(interrupted, true);
  restart();
  assert.equal((await publish()).binding.target, freeze.head);
  await control("appeal", buyer);
  const pair = await Promise.all([publish(), publish()]);
  assert.deepEqual(pair[0], pair[1]);
  const history = await nameHistory(db, name, 20, Number.MAX_SAFE_INTEGER, { check });
  assert.deepEqual(history.items.filter(row => row.currencyRegistry).map(row => row.target),
    registry.history(unit).map(event => event.id).reverse());
  const total = (await db.prepare("SELECT count(*) AS n FROM graph_names").first()).n;
  await db.prepare(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?)
    INSERT INTO graph_names(namespace,path,version,rank,target,created)
    SELECT ?, 'art/' || i,'','',?,1 FROM n`).bind(MAX_BINDINGS - total, first.binding.namespaceId, first.binding.target).run();
  assert.deepEqual(await publish(), pair[0]);
  await control("deny");
  await assert.rejects(publish());
  assert.equal((await read().resolveName(name)).target, pair[0].binding.target);
  await assert.rejects(readCurrency(read()));
});

test("oracle: a complete signed control chain and an independent home, transfer and appeal pin are required", async t => {
  const { control, publish, owner, buyer, read, restart, unit, actor } = await example(t);
  restart();
  const freeze = await control("freeze");
  const appeal = await control("appeal", buyer);
  await control("deny");
  const latest = await control("lift");
  const { binding } = await publish();
  const pins = read();
  const mayAppeal = (u, key, id) => u === unit && key === buyer.id && id === appeal.head;
  const trusted = { ...pins, mayAppeal };
  assert.deepEqual((await readCurrency(trusted)).requested, latest);
  await assert.rejects(readCurrency(pins));
  for (const bad of [{ maxEvents: 4 }, { home: buyer.id }, { operator: buyer.id },
    { currency_id: freeze.head }, { registry_head: binding.claimId, mode: "receipt" },
    { mayAppeal: () => false }, { platform: unit }])
    await assert.rejects(readCurrency({ ...trusted, ...bad }));
  for (const missing of [binding.claimId, freeze.id, freeze.head, appeal.head, latest.head]) {
    await assert.rejects(readCurrency({ ...trusted, readBlob: async id =>
      id === missing ? null : pins.readBlob(id) }));
  }
  for (const bad of [{ name: actor + "/other" }, { namespaceId: binding.target }, { claimId: binding.target },
    { currencyRegistry: false }, { version: "1" }])
    await assert.rejects(readCurrency({ ...trusted, resolveName: () => ({ ...binding, ...bad }) }));
  let reads = 0;
  await assert.rejects(readCurrency({ ...trusted, resolveName: () => ++reads === 1 ? binding :
    { ...binding, target: freeze.head } }));
  assert.equal(reads, 2);

  // A valid operator signature cannot skip the freeze that permits a lift.
  const record = { namespace: latest.namespace, unit, action: "lift", previous: latest.id,
    rationale: "lift", at: Date.now() };
  const skipped = graphRecord({ schema: "id.currency-control/v1", record, signer: owner.id,
    signature: await sign(owner.key, "currency-control", record) });
  await assert.rejects(readCurrency({ ...trusted, registry_head: skipped.id,
    resolveName: () => ({ ...binding, target: skipped.id }),
    readBlob: id => id === skipped.id ? skipped.bytes : pins.readBlob(id) }));
  // A correctly hashed envelope and a caller-supplied target are insufficient.
  for (const id of [latest.id, latest.head]) {
    const body = JSON.parse(new TextDecoder().decode(await pins.readBlob(id)));
    body.signature = "0".repeat(128);
    const forged = graphRecord(body);
    await assert.rejects(readCurrency({ ...trusted, registry_head: forged.id,
      currency_id: id === latest.id ? forged.id : latest.id,
      resolveName: () => ({ ...binding, target: forged.id }),
      readBlob: ref => ref === forged.id ? forged.bytes : pins.readBlob(ref) }));
  }
});

test("oracle: published supply follows issuance and a refund without disclosing the method reference", async t => {
  const { authority, begin, buyer, host, ledger, publish, state, read, steamId, transid } = await example(t);
  const { binding } = await publish();
  const { purchase_id } = await begin();
  state.status = "Approved";
  assert.equal((await host.service.returned(purchase_id, buyer.id)).status, "issued");
  const before = await ledger.checkpoint();
  const supply = checkpoint => readCurrencySupply({
    ...read(), authority: authority.id, count: checkpoint.record.count,
  });
  const minted = await supply(before);
  assert.equal(minted.issued, "30");
  assert.equal(minted.circulating, "30");
  state.status = "Chargedback";
  assert.equal((await host.service.refresh(purchase_id)).status, "reversed");
  const after = await ledger.checkpoint();
  const reversed = await supply(after);
  assert.equal(reversed.issued, "30");
  assert.equal(reversed.revoked, "30");
  assert.equal(reversed.circulating, "0");
  assert.deepEqual(await supply(before), minted);
  for (const id of [binding.target, before.binding.target, after.binding.target]) {
    const text = new TextDecoder().decode(await read().readBlob(id));
    for (const value of [steamId, transid, state.orderid, state.url]) assert.equal(text.includes(value), false);
  }
});
