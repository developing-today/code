import { descriptor, digest } from "../graph/pack.mjs";
import { resolveTransferPolicy } from "../graph/transfer-policy.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { sign } from "../src/payments/signing.mjs";
import { privateStorage } from "../src/private-storage.mjs";
import { transferMeter } from "../src/transfer-meter.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

export const origin = "https://storage.example.test";
export const endpoint = origin + "/private/storage";
export const defaults = { storedBytes: 300000, egressBytes: 1500000, replicaRequests: 2,
  pinRequests: 2, requestsPerMinute: 20, uploadsPerMinute: 4 };
export function item(size) {
  const bytes = new Uint8Array(size).fill(19);
  const file = { kind: "file", label: "private-label", format: "bytes", size, hash: digest(bytes), sources: [] };
  return { file, bytes, object: descriptor(file) };
}

export async function storageFixture(t, catalog, { bandwidthBytes = 512 << 10 } = {}) {
  const db = catalogDb();
  t.after(() => db.close());
  const signerKey = await signer(), accounts = new PublisherAccounts(catalog ?? db);
  const adminEmails = "storage-operator@example.invalid";
  function elevate(id, verified = true) {
    accounts.sql("INSERT OR REPLACE INTO google_emails VALUES(?,?,?,?)", id, adminEmails, +verified, Date.now());
  }
  const state = { actions: [], bytes: 0, members: new Map(), withdrawn: false };
  const policy = resolveTransferPolicy();
  const meters = new Map();
  function meter(namespace, account) {
    const key = account + "/" + namespace;
    if (!meters.has(key)) {
      const storage = catalogDb();
      t.after(() => storage.close());
      meters.set(key, transferMeter({ storage, scope: "f".repeat(64), allowed: () => true }));
    }
    return meters.get(key);
  }
  function open(resolveFile, { resolvePublished, authorizePublic } = {}) {
    return privateStorage(db, {
      origin, accounts, adminEmails, meter, resolveFile, resolvePublished, authorizePublic, operator: () => signerKey.id,
      async approve(record) {
        state.actions.push(record);
        const signature = await sign(signerKey.key, "storage-allowance", record);
        await state.approved?.();
        return signature;
      },
      classification: () => state.classification ?? "private", ceiling: () => "private",
      member: (id, group) => state.members.get(group) === id,
      authorize: (id, scope) => !state.withdrawn && (scope.account === id || state.members.get(scope.account) === id),
      transfer: () => ({ policy, expectedVersion: policy.version, bandwidthBytes,
        inputs: { parallel: 2, overheadMs: 0, latencyMs: 3, bandwidth: 100,
          load: 0.3, assemblyMs: 2, bundleRatio: 0.9 },
        onBytes(n) { state.bytes += n; state.onBytes?.(); } }),
    });
  }
  const host = open();
  const record = { actor: signerKey.id, account: null, previous: null, at: Date.now(), limits: defaults };
  const initial = await host.installDefault({ record, signature: await sign(signerKey.key, "storage-allowance", record) });
  return { host, accounts, adminEmails, elevate, meter, state, db, initial, open };
}
