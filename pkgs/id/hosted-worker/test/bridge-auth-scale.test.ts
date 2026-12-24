// Clock-guard, empty-body digest fast-path, and observability tests for bridge-auth.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  authTranscript,
  bodyHashHex,
  bridgeAuthStats,
  checkResumeToken,
  issueNonce,
  issueResumeToken,
  resetBridgeAuthStats,
  restoreVerifiedBridgePeer,
  VERIFIED_PEER_TTL_MS,
  verifyProof,
} from "../src/bridge-auth.ts";
import { bytesToHex, importIdKey } from "../src/ed25519.ts";
import type { BridgeStore } from "../src/bridge-store.ts";

function fakeMetaStore(): BridgeStore & { meta: Map<string, string> } {
  const meta = new Map<string, string>();
  return {
    meta,
    metaGet(key: string) {
      return meta.get(key) ?? null;
    },
    metaSet(key: string, value: string) {
      meta.set(key, value);
    },
    metaDelete(key: string) {
      meta.delete(key);
    },
  } as unknown as BridgeStore & { meta: Map<string, string> };
}

const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

test("issueNonce and issueResumeToken fail closed on non-finite timestamps or empty bindingId", () => {
  resetBridgeAuthStats();
  const store = fakeMetaStore();
  assert.throws(() => issueNonce(store, Number.NaN), RangeError);
  assert.throws(() => issueNonce(store, Number.POSITIVE_INFINITY), RangeError);
  assert.throws(() => issueResumeToken(store, BINDING, Number.NaN), RangeError);
  assert.throws(() => issueResumeToken(store, "", 1_000), RangeError);
  assert.equal(bridgeAuthStats().noncesIssued, 0);
  assert.equal(bridgeAuthStats().resumeTokensIssued, 0);
});

test("restoreVerifiedBridgePeer fails closed on missing expiresAt or non-finite nowMs and tracks metrics", async () => {
  resetBridgeAuthStats();
  const store = fakeMetaStore();
  const key = await importIdKey(new Uint8Array(32).fill(9));
  const { nonce } = issueNonce(store, 1_000);
  const emptyBody = new Uint8Array(0);
  const sigHex = bytesToHex(await key.sign(authTranscript(BINDING, nonce, "ws", bodyHashHex(emptyBody))));

  const peer = await verifyProof(store, {
    bindingId: BINDING,
    irohHex: key.publicHex,
    context: "ws",
    body: emptyBody,
    nonce,
    signatureHex: sigHex,
    nowMs: 1_500,
    persistPeer: true,
  });
  assert.ok(peer && peer.receiptId);
  assert.equal(bridgeAuthStats().emptyBodyHashHits, 1);
  assert.equal(bridgeAuthStats().proofsVerified, 1);

  // Non-finite nowMs must fail closed rather than bypassing expiry.
  assert.equal(await restoreVerifiedBridgePeer(store, peer.receiptId, BINDING, key.publicHex, "ws", Number.NaN), null);

  // Valid restore increments peersRestored.
  const restored = await restoreVerifiedBridgePeer(store, peer.receiptId, BINDING, key.publicHex, "ws", 2_000);
  assert.ok(restored);
  assert.equal(bridgeAuthStats().peersRestored, 1);

  // Missing expiresAt in persisted record must fail closed.
  const metaKey = `bridge:verified-peer:${peer.receiptId}`;
  const raw = JSON.parse(store.metaGet(metaKey)!) as Record<string, unknown>;
  delete raw.expiresAt;
  store.metaSet(metaKey, JSON.stringify(raw));
  assert.equal(await restoreVerifiedBridgePeer(store, peer.receiptId, BINDING, key.publicHex, "ws", 2_000), null);

  // Expired record increments peersExpired and deletes the meta entry.
  raw.expiresAt = 1_500 + VERIFIED_PEER_TTL_MS;
  store.metaSet(metaKey, JSON.stringify(raw));
  assert.equal(
    await restoreVerifiedBridgePeer(
      store,
      peer.receiptId,
      BINDING,
      key.publicHex,
      "ws",
      1_500 + VERIFIED_PEER_TTL_MS + 1,
    ),
    null,
  );
  assert.equal(store.metaGet(metaKey), null);
  assert.equal(bridgeAuthStats().peersExpired, 1);
});

test("resume token metrics distinguish valid and rejected checks", () => {
  resetBridgeAuthStats();
  const store = fakeMetaStore();
  const token = issueResumeToken(store, BINDING, 10_000);
  assert.equal(checkResumeToken(store, token, BINDING, 10_500), true);
  assert.equal(checkResumeToken(store, token, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 10_500), false);
  assert.equal(checkResumeToken(store, "missing", BINDING, 10_500), false);

  const stats = bridgeAuthStats();
  assert.equal(stats.resumeTokensIssued, 1);
  assert.equal(stats.resumeTokensValid, 1);
  assert.equal(stats.resumeTokensRejected, 2);
});
