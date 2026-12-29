// Disposable SQL publisher, signed policies and one scoped telemetry lane.
// The private Linux service takes these decisions from its host instead.
import assert from "node:assert/strict";
import { digest } from "../graph/pack.mjs";
import { privateRocArchives } from "../scripts/roc-archive.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { sign } from "../src/payments/signing.mjs";
import { storageHost } from "../src/storage-host.mjs";
import { transferMeter } from "../src/transfer-meter.mjs";
import { signer } from "./payments/conformance.mjs";

const limits = { storedBytes: 32 << 20, egressBytes: 1 << 20, replicaRequests: 2, pinRequests: 2,
  requestsPerMinute: 30, uploadsPerMinute: 5 };
const id = text => digest(new TextEncoder().encode(text));

async function groupRoot(authority, actor, key, account) {
  const issued = Date.now();
  const claims = new NamedClaims(authority, {
    normalize: raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() }),
    evidence: (who, normalized, skeleton) => ({
      actor: who, owner: who, normalized, skeleton, classification: "public", ceiling: "public", issued,
      expires: issued + 86_400_000, standing: "good", gate: "standard", verification: null, minAgeMs: 0, minActivity: 1,
    }),
  });
  const namespace = (await claims.claim(actor, "Studio")).genesis.id;
  const control = new NamespaceControl(authority, {
    key: who => who.slice(2), ceiling: () => "public", groupExists: group => group === account,
    membership: (group, who) => group === account && who === actor ? id("member") : null,
  });
  let era = control.inspect(namespace, actor).era;
  const act = async (operation, data) => control.commit(await signControl(key, {
    schema: "id.namespace.control/v1", namespace, actor, era, operation, nonce: crypto.randomUUID(),
    at: Date.now(), data,
  }));
  const offer = await act("offer", { recipient: account });
  era = (await act("accept", { offer: offer.id })).outcome.era;
  return { namespace, async restore() {
    const next = await act("offer", { recipient: actor });
    await act("accept", { offer: next.id });
  } };
}

export async function archiveFixture(storage, authority, { publisher, actor = publisher, key, lookups = [] }) {
  const admin = await signer();
  const group = publisher.startsWith("g-");
  const account = group ? "group:" + id(publisher) : publisher;
  const { namespace, restore } = group ? await groupRoot(authority, actor, key, account) :
    { namespace: (await authority.primary(actor)).genesis.id };
  const meter = transferMeter({ storage, scope: "f".repeat(64), allowed: () => true });
  const state = { allowed: true, ceiling: "private", lost: false, actions: [] };
  const config = {
    operator: () => admin.id, ceiling: () => state.ceiling,
    access: (session, principal) => session === admin ? "operator" :
      session === actor && principal === account ? "publisher" : null,
    locate: pin => pin.publisher === publisher ? { namespace, account } : {},
    authorize(pin) {
      state.actions.push(pin.action);
      if (pin.action === "read") lookups.push(pin.key);
      return state.allowed && pin.namespace === namespace && pin.account === account;
    },
    meter(ns, owner) {
      if (state.lost) throw Error("telemetry unavailable");
      assert.equal(ns, namespace);
      assert.equal(owner, account);
      return meter;
    },
  };
  // Configure and inspect via the ordinary storage host, proving that
  // archives do not have a second independent budget or reporting system.
  const policy = storageHost(storage, { ...config, authority }).allowances;
  async function configure(principal, overrides) {
    const previous = policy.head(admin, principal)?.id ?? null;
    const record = { previous, account: principal, limits: { ...limits, ...overrides }, actor: admin.id, at: Date.now() };
    return policy.configure({ record, signature: await sign(admin.key, "storage-allowance", record) });
  }
  await configure(null, {});
  return { account, namespace, state, meter, admin, config, restore,
    open: () => privateRocArchives(storage, config),
    report: () => policy.namespace(actor, namespace),
    limits: overrides => configure(account, overrides) };
}
