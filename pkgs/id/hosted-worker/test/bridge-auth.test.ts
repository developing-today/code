// Unit tests for bridge-auth.ts: fail-closed expiry/length hardening,
// single-use nonce consumption, resume token checks, and empty-body transcript caching.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  assertVerifiedBridgeBatch,
  authTranscript,
  bodyHashHex,
  checkResumeToken,
  issueNonce,
  issueResumeToken,
  mintVerifiedBridgeBatch,
  NONCE_TTL_MS,
  restoreVerifiedBridgePeer,
  RESUME_TOKEN_TTL_MS,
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

test("verifyProof fails closed on corrupted or non-finite expiresAt and malformed key/signature lengths", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(7));
  const body = new TextEncoder().encode("payload");
  const nonce = "ab".repeat(32);
  const sigHex = bytesToHex(await key.sign(authTranscript(BINDING, nonce, "push", bodyHashHex(body))));

  // Missing/NaN expiresAt in persisted meta must fail closed (previously `nowMs > undefined` was false).
  for (const badRecord of [
    JSON.stringify({ nonce }),
    JSON.stringify({ nonce, expiresAt: "not-a-number" }),
    JSON.stringify({ nonce, expiresAt: null }),
  ]) {
    const store = fakeMetaStore();
    store.metaSet("bridge:nonce", badRecord);
    const verified = await verifyProof(store, {
      bindingId: BINDING,
      irohHex: key.publicHex,
      context: "push",
      body,
      nonce,
      signatureHex: sigHex,
      nowMs: 1_000,
    });
    assert.equal(verified, null, `expected fail-closed for ${badRecord}`);
    assert.equal(store.metaGet("bridge:nonce"), null, "nonce is consumed even on failure");
  }

  // Non-finite nowMs fails closed.
  const storeNaN = fakeMetaStore();
  storeNaN.metaSet("bridge:nonce", JSON.stringify({ nonce, expiresAt: 10_000 }));
  assert.equal(
    await verifyProof(storeNaN, {
      bindingId: BINDING,
      irohHex: key.publicHex,
      context: "push",
      body,
      nonce,
      signatureHex: sigHex,
      nowMs: Number.NaN,
    }),
    null,
  );

  // Wrong key or signature byte length fails fast without throwing.
  const storeLen = fakeMetaStore();
  storeLen.metaSet("bridge:nonce", JSON.stringify({ nonce, expiresAt: 10_000 }));
  assert.equal(
    await verifyProof(storeLen, {
      bindingId: BINDING,
      irohHex: "aa".repeat(16),
      context: "push",
      body,
      nonce,
      signatureHex: sigHex,
      nowMs: 1_000,
    }),
    null,
  );
  storeLen.metaSet("bridge:nonce", JSON.stringify({ nonce, expiresAt: 10_000 }));
  assert.equal(
    await verifyProof(storeLen, {
      bindingId: BINDING,
      irohHex: key.publicHex,
      context: "push",
      body,
      nonce,
      signatureHex: "bb".repeat(32),
      nowMs: 1_000,
    }),
    null,
  );
});

test("verifyProof persists peer and restoreVerifiedBridgePeer verifies and enforces expiry", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(9));
  const store = fakeMetaStore();
  const issued = issueNonce(store, 1_000);
  assert.equal(issued.expiresAt, 1_000 + NONCE_TTL_MS);

  const empty = new Uint8Array(0);
  const sigHex = bytesToHex(await key.sign(authTranscript(BINDING, issued.nonce, "ws", bodyHashHex(empty))));
  const peer = await verifyProof(store, {
    bindingId: BINDING,
    irohHex: key.publicHex,
    context: "ws",
    body: empty,
    nonce: issued.nonce,
    signatureHex: sigHex,
    nowMs: 2_000,
    persistPeer: true,
  });
  assert.ok(peer && peer.receiptId);

  // Restore succeeds while fresh.
  const restored = await restoreVerifiedBridgePeer(store, peer.receiptId, BINDING, key.publicHex, "ws", 3_000);
  assert.ok(restored);
  assert.equal(restored.bindingId, BINDING);

  // Batch receipt binds exact body bytes.
  const batchBytes = new TextEncoder().encode("batch-1");
  const receipt = mintVerifiedBridgeBatch(restored, batchBytes);
  assertVerifiedBridgeBatch(receipt, BINDING, "ws", batchBytes);
  assert.throws(() => assertVerifiedBridgeBatch(receipt, BINDING, "ws", new TextEncoder().encode("batch-2")));

  // Restore fails and prunes once expired.
  const expired = await restoreVerifiedBridgePeer(
    store,
    peer.receiptId,
    BINDING,
    key.publicHex,
    "ws",
    2_000 + 24 * 3600 * 1000 + 1,
  );
  assert.equal(expired, null);
  assert.equal(store.metaGet(`bridge:verified-peer:${peer.receiptId}`), null);
});

test("checkResumeToken fails closed and prunes on expired or corrupted metadata", () => {
  const store = fakeMetaStore();
  const tok = issueResumeToken(store, BINDING, 1_000);
  assert.equal(checkResumeToken(store, tok, BINDING, 1_000 + RESUME_TOKEN_TTL_MS), true);
  assert.equal(checkResumeToken(store, tok, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 1_000), false);
  assert.equal(checkResumeToken(store, tok, BINDING, Number.NaN), false);
  assert.equal(checkResumeToken(store, tok, BINDING, 1_000 + RESUME_TOKEN_TTL_MS + 1), false);
  assert.equal(store.metaGet(`bridge:resume:${tok}`), null, "expired token is deleted");

  // Corrupted expiresAt fails closed and is pruned.
  store.metaSet("bridge:resume:corrupt", JSON.stringify({ bindingId: BINDING }));
  assert.equal(checkResumeToken(store, "corrupt", BINDING, 1_000), false);
  assert.equal(store.metaGet("bridge:resume:corrupt"), null);
});

test("verifyProof and restoreVerifiedBridgePeer reject transcript-breaking bindingId, invalid context, and malformed nonce", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(11));
  const body = new TextEncoder().encode("payload");
  const nonce = "cd".repeat(32);

  // Newline-injected bindingId fails closed and still consumes the single-use nonce.
  const injectedBinding = `${BINDING}\n${nonce}\npush`;
  const sigInjected = bytesToHex(await key.sign(authTranscript(injectedBinding, nonce, "push", bodyHashHex(body))));
  const storeInjected = fakeMetaStore();
  storeInjected.metaSet("bridge:nonce", JSON.stringify({ nonce, expiresAt: 10_000 }));
  assert.equal(
    await verifyProof(storeInjected, {
      bindingId: injectedBinding,
      irohHex: key.publicHex,
      context: "push",
      body,
      nonce,
      signatureHex: sigInjected,
      nowMs: 1_000,
    }),
    null,
  );
  assert.equal(storeInjected.metaGet("bridge:nonce"), null, "nonce is consumed on rejected bindingId");

  // Unknown runtime AuthContext fails closed.
  const storeBadCtx = fakeMetaStore();
  storeBadCtx.metaSet("bridge:nonce", JSON.stringify({ nonce, expiresAt: 10_000 }));
  const badCtx = "admin-override" as unknown as "push";
  const sigBadCtx = bytesToHex(await key.sign(authTranscript(BINDING, nonce, badCtx, bodyHashHex(body))));
  assert.equal(
    await verifyProof(storeBadCtx, {
      bindingId: BINDING,
      irohHex: key.publicHex,
      context: badCtx,
      body,
      nonce,
      signatureHex: sigBadCtx,
      nowMs: 1_000,
    }),
    null,
  );

  // restoreVerifiedBridgePeer rejects empty receiptId, newline bindingId, invalid topic, and non-64-hex persisted nonce.
  const storeRestore = fakeMetaStore();
  const emptySig = bytesToHex(
    await key.sign(authTranscript(BINDING, "not-hex-nonce", "ws", bodyHashHex(new Uint8Array(0)))),
  );
  storeRestore.metaSet(
    "bridge:verified-peer:bad-nonce",
    JSON.stringify({
      bindingId: BINDING,
      peerId: key.publicHex,
      topic: "ws",
      nonce: "not-hex-nonce",
      signatureHex: emptySig,
      expiresAt: 10_000,
    }),
  );
  assert.equal(await restoreVerifiedBridgePeer(storeRestore, "", BINDING, key.publicHex, "ws", 1_000), null);
  assert.equal(
    await restoreVerifiedBridgePeer(storeRestore, "bad-nonce", `${BINDING}\nextra`, key.publicHex, "ws", 1_000),
    null,
  );
  assert.equal(await restoreVerifiedBridgePeer(storeRestore, "bad-nonce", BINDING, key.publicHex, badCtx, 1_000), null);
  assert.equal(await restoreVerifiedBridgePeer(storeRestore, "bad-nonce", BINDING, key.publicHex, "ws", 1_000), null);

  // issueResumeToken and checkResumeToken reject newline or empty bindingId / empty token.
  assert.throws(() => issueResumeToken(storeRestore, `${BINDING}\nforged`, 1_000), RangeError);
  const tok = issueResumeToken(storeRestore, BINDING, 1_000);
  assert.equal(checkResumeToken(storeRestore, "", BINDING, 1_000), false);
  assert.equal(checkResumeToken(storeRestore, tok, "", 1_000), false);
  assert.equal(checkResumeToken(storeRestore, tok, `${BINDING}\nforged`, 1_000), false);
});
