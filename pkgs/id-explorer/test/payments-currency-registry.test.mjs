import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import defaults from "../src/payments/currency-defaults.json" with { type: "json" };
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const platform = "unit-1", unit = "unit-2";
const namespace = commitment("namespace", "operator"), world = commitment("world", "shop");
const at = 1_800_000_000_000;

async function fixture(t) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const [operator, treasury, user] = await Promise.all([signer(), signer(), signer()]);
  const live = { key: treasury.id, holder: user.id };
  const trust = { operator: operator.id, namespace, platform, now: () => at,
    treasury: id => id === world ? live.key : null,
    mayAppeal: (name, key) => name === platform && key === live.holder };
  const registry = new CurrencyRegistry(storage, trust);
  const main = { namespace, unit: platform, kind: "platform", world: null, issuer: operator.id,
    label: defaults.platform.label, transferable: true, platform_functions: true, revocation: "operator",
    accepts: [platform], provisional_policy: null, rate_type: "fixed", at };
  const token = { ...main, unit, world, kind: "world", issuer: treasury.id, label: "Shop credits",
    platform_functions: false, revocation: "none", accepts: [platform, unit], rate_type: "market" };
  async function signed(record, issuer = treasury, admin = operator) {
    return { record, signature: await sign(admin.key, "currency-registration", record),
      issuerSignature: record.kind === "world" ? await sign(issuer.key, "currency-issuer", record) : null };
  }
  async function operation(name, action, by = operator, previous = registry.head(name).head) {
    const record = { namespace, unit: name, previous, action, rationale: "incident-37", at };
    return { record, signature: await sign(by.key, "currency-control", record) };
  }
  return { registry, main, token, signed, operator, treasury, user, live, storage, trust, operation };
}

test("#32557 namespace registration, separate treasury proof and neutral LedgerCore projections survive restart", async t => {
  const { registry, main, token, signed, storage, trust, operator, treasury } = await fixture(t);
  const first = await registry.register(await signed(main));
  const proof = await signed(token);
  const issued = await registry.register(proof);
  const again = new CurrencyRegistry(storage, trust);
  assert.deepEqual(await again.register(proof), issued);
  assert.equal(again.resolve(platform).label, defaults.platform.label);
  assert.equal(again.resolve(unit).label, token.label);
  assert.ok(again.accepts(platform, platform));
  assert.ok(again.accepts(unit, platform));
  assert.ok(again.accepts(unit, unit));
  assert.equal(again.accepts(platform, unit), false);
  assert.equal(again.accepts(unit, "future"), false);
  assert.equal(again.resolve("future"), null);
  assert.deepEqual(again.policy(unit), { operator: operator.id, issuer: treasury.id, transferable: true,
    revocation: "none", rate_type: token.rate_type, registry_head: issued.id,
    currency_id: issued.id, currency_frozen: false });
  assert.equal(again.policy(platform).revocation, "operator");
  assert.equal(again.policy(platform).issuer, operator.id);
  assert.equal(again.policy(platform).currency_id, first.id);
  assert.notEqual(first.id, issued.id);
  const graph = again.provenance(issued.id);
  assert.equal(graph.id, descriptor(graph.file));
  assert.equal(graph.file.hash, digest(graph.bytes));
  const data = JSON.parse(new TextDecoder().decode(graph.bytes));
  assert.deepEqual(data.record, token);
  assert.ok(await verifies(operator.id, data.signature, "currency-registration", data.record));
  assert.ok(await verifies(treasury.id, data.issuerSignature, "currency-issuer", data.record));
  assert.equal(again.history(unit).length, 1);
  assert.throws(() => again.resolve(unit).accepts.pop());
  assert.throws(() => { again.policy(unit).issuer = operator.id; });
  await assert.rejects(again.register(await signed({ ...token, label: "Other" })), /already-registered/);
  assert.throws(() => new CurrencyRegistry(storage, { ...trust, operator: treasury.id }));
  assert.throws(() => storage.sql.exec("DELETE FROM currency_registry"));
  assert.throws(() => storage.sql.exec("UPDATE currency_registry SET data='{}'"));
});

test("#32557 signed rules cannot substitute the mint, enable world revocation or change platform acceptance", async t => {
  const { registry, main, token, operator, user, treasury, signed, live } = await fixture(t);
  for (const changes of [{ issuer: treasury.id }, { unit }, { accepts: [platform, unit] },
    { platform_functions: false }, { revocation: "none" }, { namespace: world }, { rate: 5 }])
    await assert.rejects(registry.register(await signed({ ...main, ...changes })));
  for (const changes of [{ unit: platform }, { revocation: "operator" }, { revocation: "issuer" },
    { platform_functions: true }, { world: namespace }, { label: " " }, { accepts: [platform, platform] },
    { at: at + 1 }, { provisional_policy: world }])
    await assert.rejects(registry.register(await signed({ ...token, ...changes })));
  await assert.rejects(registry.register(await signed({ ...token, issuer: operator.id }, operator)));
  await assert.rejects(registry.register(await signed({ ...token, issuer: user.id }, user)));
  await assert.rejects(registry.register(await signed(token, user)));
  await assert.rejects(registry.register(await signed(token, treasury, user)));
  const original = await signed(token);
  await assert.rejects(registry.register({ ...original, issuerSignature: null }));
  await assert.rejects(registry.register({ ...original, record: { ...token, transferable: false } }));
  let invoked = false;
  await assert.rejects(registry.register({ ...original,
    record: { ...token, get issuer() { invoked = true; return treasury.id; } } }));
  assert.equal(invoked, false);
  assert.equal(registry.head(platform), null);
  assert.equal(registry.head(unit), null);
  const pending = registry.register(original);
  live.key = user.id;
  await assert.rejects(pending);
  live.key = treasury.id;
  const stored = registry.register(original);
  token.accepts.length = 0;
  assert.deepEqual((await stored).accepts, [platform, unit]);
  live.key = null;
  assert.equal(registry.resolve(unit), null);
  assert.equal(registry.policy(unit, { includeFrozen: true }), null);
  assert.equal(registry.head(unit).issuer, treasury.id);
});

test("#32557 provisional registration references the standing owner policy and excludes general FX", async t => {
  const { registry, main, signed } = await fixture(t);
  const pair = { ...main, unit: "unit-3", kind: "provisional", label: "Pending credits", accepts: [],
    provisional_policy: commitment("policy", "limited"), transferable: false };
  await assert.rejects(registry.register(await signed(pair)));
  const configured = { ...main, label: "Credits" };
  assert.equal((await registry.register(await signed(configured))).label, configured.label);
  for (const changes of [{ transferable: true }, { provisional_policy: null }, { accepts: [platform] }])
    await assert.rejects(registry.register(await signed({ ...pair, ...changes })));
  await registry.register(await signed(pair));
  assert.equal(registry.policy(pair.unit).provisional_policy, pair.provisional_policy);
  assert.equal(registry.accepts(pair.unit, platform), false);
  assert.equal(registry.accepts(platform, pair.unit), false);
});

test("#32557 emergency freeze, appeal and lifting retain immutable, independently signed history", async t => {
  const { registry, main, token, signed, treasury, user, operation, storage, trust } = await fixture(t);
  await registry.register(await signed(main));
  const root = await registry.register(await signed(token));
  await assert.rejects(registry.control(await operation(unit, "freeze", treasury)));
  const freeze = await operation(unit, "freeze");
  const stopped = await registry.control(freeze);
  assert.equal(stopped.id, root.id);
  assert.equal(stopped.head, stopped.freeze_id);
  assert.deepEqual(await registry.control(freeze), stopped);
  assert.equal(registry.policy(unit), null);
  assert.equal(registry.resolve(unit), null);
  assert.equal(registry.accepts(unit, platform), false);
  assert.ok(registry.policy(platform));
  const during = registry.policy(unit, { includeFrozen: true });
  assert.ok(during.currency_frozen);
  assert.equal(during.registry_head, stopped.head);
  await assert.rejects(registry.control(await operation(unit, "deny")));
  await assert.rejects(registry.control(await operation(unit, "appeal", user)));
  const stale = await operation(unit, "lift");
  const appealed = await registry.control(await operation(unit, "appeal", treasury));
  assert.equal(appealed.appeal_id, appealed.head);
  assert.equal(appealed.freeze_id, stopped.head);
  await assert.rejects(registry.control(stale), /stale-currency-control/);
  await assert.rejects(registry.control(await operation(unit, "lift", treasury)));
  const denied = await registry.control(await operation(unit, "deny"));
  assert.equal(denied.status, "frozen");
  const lifted = await registry.control(await operation(unit, "lift"));
  assert.equal(lifted.status, "active");
  assert.equal(lifted.freeze_id, null);
  assert.notEqual(lifted.head, root.head);
  assert.equal(registry.policy(unit).registry_head, lifted.head);
  const again = new CurrencyRegistry(storage, trust);
  const page = again.history(unit, 0, 2);
  const history = [...page, ...again.history(unit, page.at(-1).seq)];
  assert.deepEqual(history.map(row => row.id), [root.id, stopped.head, appealed.head, denied.head, lifted.head]);
  for (const [i, row] of history.entries()) {
    if (i === 0) continue;
    assert.equal(row.record.previous, history[i - 1].id);
    assert.ok(await verifies(row.signer, row.signature, "currency-control", row.record));
    assert.equal(again.provenance(row.id).id, row.id);
  }
  assert.throws(() => again.history(unit, 0, 101));
});

test("#32557 affected holder authority must still exist when a platform appeal commits", async t => {
  const { registry, main, signed, operation, live, user } = await fixture(t);
  await registry.register(await signed(main));
  await registry.control(await operation(platform, "freeze"));
  const proof = { ...await operation(platform, "appeal", user), appellant: user.id };
  const raced = registry.control(proof);
  live.holder = null;
  await assert.rejects(raced);
  live.holder = user.id;
  const appealed = await registry.control(proof);
  assert.equal(appealed.appeal_id, appealed.head);
  assert.equal(registry.history(platform).at(-1).signer, user.id);
});
