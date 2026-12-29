import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { acceptProvisional, isProvisionalPolicy, provisionalGraph, provisionalWindow,
  verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { signer } from "./payments/conformance.mjs";

const graph = label => commitment("fixture", label);
const namespace = graph("operator"), app = graph("shop");
const day = 86_400_000;

async function fixture() {
  const [owner, shop, user] = await Promise.all([signer(), signer(), signer()]);
  const pin = { namespace, owner: owner.id, provisional: "unit-p", currency: "unit" };
  const record = { ...pin, label: "Pending credits", currencyLabel: "Credits", transferable: false,
    windows: { steam: 7 * day, alternative: day, immediate: 0 },
    trusted: [{ recipient: shop.id, purposes: ["compute", "privileges"] },
      { app, purposes: ["gear", "platform-goods"] }] };
  async function signed(data = record, key = owner.key, domain = "provisional-policy") {
    return { record: data, signature: await sign(key, domain, data) };
  }
  const envelope = await signed();
  return { pin, record, owner, shop, user, signed, envelope,
    policy: await verifyProvisionalPolicy(envelope, pin) };
}

test("#32556 the owner signs both currency identities and registry metadata under a pinned namespace", async () => {
  const { pin, record, user, signed, envelope, policy } = await fixture();
  assert.equal(policy.provisional, pin.provisional);
  assert.equal(policy.currency, pin.currency);
  assert.equal(policy.label, record.label);
  assert.equal(policy.currencyLabel, record.currencyLabel);
  assert.ok(isProvisionalPolicy(policy));
  assert.equal(isProvisionalPolicy(structuredClone(policy)), false);
  assert.throws(() => provisionalGraph({ ...policy }));
  assert.throws(() => provisionalWindow({ ...policy }, "steam", 0, 0));
  assert.throws(() => acceptProvisional({ ...policy }, { kind: "purchase", to: policy.owner, purpose: "gear" }));
  const { id, file, bytes } = provisionalGraph(policy);
  assert.equal(file.hash, digest(bytes));
  assert.equal(id, descriptor(file));
  assert.equal(id, policy.id);
  const copy = JSON.parse(new TextDecoder().decode(bytes));
  assert.deepEqual(copy.record, record);
  assert.deepEqual(await verifyProvisionalPolicy(copy, pin), policy);
  await assert.rejects(verifyProvisionalPolicy({ ...copy, schema: "id.other/v1" }, pin));
  for (const other of [{ namespace: graph("world") }, { owner: user.id }, { currency: "other" },
    { provisional: "other-p" }])
    await assert.rejects(verifyProvisionalPolicy(envelope, { ...pin, ...other }));
  await assert.rejects(verifyProvisionalPolicy(await signed(record, user.key), pin));
  await assert.rejects(verifyProvisionalPolicy(await signed({ ...record, owner: user.id }, user.key), pin));
  for (const change of [{ label: "Different" }, { windows: { steam: day } }, { trusted: [] }])
    await assert.rejects(verifyProvisionalPolicy({ ...envelope, record: { ...record, ...change } }, pin));
  const changed = await verifyProvisionalPolicy(await signed({ ...record, windows: { steam: day } }), pin);
  assert.notEqual(policy.id, changed.id);
  assert.equal(provisionalWindow(policy, "steam", 0, day).exchangeable, false);
  assert.equal(provisionalWindow(changed, "steam", 0, day).exchangeable, true);
});

test("#32556 the method and authenticated issuance time define complementary exchange and reversal windows", async () => {
  const { policy } = await fixture();
  const issued = 1_800_000_000_000;
  const until = issued + 7 * day;
  assert.deepEqual(provisionalWindow(policy, "steam", issued, until - 1),
    { until, reversible: true, exchangeable: false });
  assert.deepEqual(provisionalWindow(policy, "steam", issued, until),
    { until, reversible: false, exchangeable: true });
  assert.equal(provisionalWindow(policy, "alternative", issued, issued + day).exchangeable, true);
  assert.equal(provisionalWindow(policy, "immediate", issued, issued).reversible, false);
  assert.equal(provisionalWindow(policy, "steam", issued + 1, until).reversible, true);
  for (const method of ["unknown", "STEAM", "toString", "__proto__", "constructor", null])
    assert.throws(() => provisionalWindow(policy, method, issued, until));
  for (const [start, now] of [[-1, 0], [0, 0.5], [0, Infinity], [issued, issued - 1],
    [Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER]])
    assert.throws(() => provisionalWindow(policy, "steam", start, now));
});

test("#32556 M4 restricts trusted commerce by recipient and purpose and never permits gifts or trades", async () => {
  const { owner, shop, user, policy, record, pin, signed } = await fixture();
  const rights = { usable: true, transferable: false };
  for (const purpose of ["gear", "platform-goods", "compute", "privileges"])
    assert.deepEqual(acceptProvisional(policy, { kind: "purchase", to: owner.id, purpose }), rights);
  for (const purpose of ["compute", "privileges"])
    assert.deepEqual(acceptProvisional(policy, { kind: "charge", to: shop.id, purpose }), rights);
  const purchase = { kind: "purchase", to: user.id, purpose: "gear" };
  const entitlement = acceptProvisional(policy, { ...purchase, app });
  assert.deepEqual(entitlement, rights);
  assert.throws(() => { entitlement.transferable = true; });
  const rotated = await signer();
  assert.deepEqual(acceptProvisional(policy, { ...purchase, app, to: rotated.id, purpose: "platform-goods" }), rights);
  for (const update of [{}, { app: graph("not-shop") }, { to: shop.id }, { app, purpose: "compute" },
    { purpose: "trade", to: owner.id }, { to: owner.id, gift: true }, { to: owner.id, purpose: "unknown" }])
    assert.throws(() => acceptProvisional(policy, { ...purchase, ...update }));
  for (const kind of ["transfer", "gift", "grant", "trade", "exchange", "hold", "issuance"])
    assert.throws(() => acceptProvisional(policy, { ...purchase, kind, to: owner.id, app }));
  const restricted = await verifyProvisionalPolicy(await signed({ ...record, trusted: [] }), pin);
  assert.throws(() => acceptProvisional(restricted, { ...purchase, app }));
  assert.deepEqual(acceptProvisional(restricted, { ...purchase, to: owner.id }), rights);
});

test("#32556 policy parsing captures immutable data and refuses ambiguous rules or extra metadata", async () => {
  const { pin, record, signed, envelope, policy, shop } = await fixture();
  for (const change of [{ transferable: true }, { label: " " }, { currencyLabel: "a\nb" },
    { windows: {} }, { windows: { steam: -1 } }, { windows: { steam: "1" } },
    { trusted: [{ app, purposes: ["gift"] }] }, { trusted: [{ app, purposes: [] }] },
    { trusted: [{ app, recipient: shop.id, purposes: ["gear"] }] },
    { trusted: [{ app, purposes: ["gear", "gear"] }] }, { trusted: [record.trusted[0], record.trusted[0]] },
    { reference: "private" }, { account: shop.id }, { windows: { steam: { ms: 5 } } }])
    await assert.rejects(verifyProvisionalPolicy(await signed({ ...record, ...change }), pin));
  const same = { ...pin, currency: pin.provisional };
  await assert.rejects(verifyProvisionalPolicy(await signed({ ...record, ...same }), same));
  let read = false;
  const unsafe = { ...record, get windows() { read = true; return record.windows; } };
  await assert.rejects(verifyProvisionalPolicy({ ...envelope, record: unsafe }, pin));
  assert.equal(read, false);
  const pending = verifyProvisionalPolicy(envelope, pin);
  record.windows.steam = 0;
  record.trusted[0].purposes.push("gear");
  const verified = await pending;
  assert.deepEqual(verified, policy);
  assert.throws(() => { verified.windows.steam = 0; });
  assert.throws(() => { verified.trusted[0].purposes.push("gear"); });
  assert.throws(() => acceptProvisional(verified, { kind: "purchase", to: shop.id, purpose: "gear" }));
});
