// Lane C (1027z) scale and hardening tests for src/bridge-auth.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  MAX_META_SESSIONS_PER_PREFIX,
  NONCE_TTL_MS,
  RESUME_TOKEN_TTL_MS,
  authTranscript,
  bodyHashHex,
  bridgeAuthStats,
  checkResumeToken,
  issueNonce,
  issueResumeToken,
  mintVerifiedBridgeBatch,
  assertVerifiedBridgeBatch,
  resetBridgeAuthStats,
  restoreVerifiedBridgePeer,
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

const BINDING_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BINDING_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

test("high-volume nonce issuance, replay consumption, and TTL expiry fail closed", async () => {
  resetBridgeAuthStats();
  const store = fakeMetaStore();
  const key = await importIdKey(new Uint8Array(32).fill(11));
  const body = new TextEncoder().encode("batch-payload-1027z");

  for (let i = 0; i < 40; i += 1) {
    const now = 10_000 + i * 10;
    const { nonce, expiresAt } = issueNonce(store, now);
    assert.equal(expiresAt, now + NONCE_TTL_MS);

    const sig = bytesToHex(await key.sign(authTranscript(BINDING_A, nonce, "push", bodyHashHex(body))));
    const peer = await verifyProof(store, {
      bindingId: BINDING_A,
      irohHex: key.publicHex,
      context: "push",
      body,
      nonce,
      signatureHex: sig,
      nowMs: now + 1,
    });
    assert.ok(peer);
    assert.equal(peer.bindingId, BINDING_A);

    const batch = mintVerifiedBridgeBatch(peer, body);
    assert.doesNotThrow(() => assertVerifiedBridgeBatch(batch, BINDING_A, "push", body));
    assert.throws(() => assertVerifiedBridgeBatch(batch, BINDING_A, "heads", body), /invalid or bound/);

    // Replaying the same nonce must fail closed.
    assert.equal(
      await verifyProof(store, {
        bindingId: BINDING_A,
        irohHex: key.publicHex,
        context: "push",
        body,
        nonce,
        signatureHex: sig,
        nowMs: now + 2,
      }),
      null,
    );
    assert.equal(store.metaGet("bridge:nonce"), null);
  }

  // Expired nonce fails closed.
  const { nonce: expiredNonce } = issueNonce(store, 50_000);
  const expiredSig = bytesToHex(
    await key.sign(authTranscript(BINDING_A, expiredNonce, "heads", bodyHashHex(new Uint8Array(0)))),
  );
  assert.equal(
    await verifyProof(store, {
      bindingId: BINDING_A,
      irohHex: key.publicHex,
      context: "heads",
      body: new Uint8Array(0),
      nonce: expiredNonce,
      signatureHex: expiredSig,
      nowMs: 50_000 + NONCE_TTL_MS + 1,
    }),
    null,
  );
  assert.equal(store.metaGet("bridge:nonce"), null);

  const stats = bridgeAuthStats();
  assert.equal(stats.noncesIssued, 41);
  assert.equal(stats.proofsVerified, 40);
  assert.equal(stats.proofsRejected, 41);
});

test("resume tokens enforce binding isolation, TTL bounds, and prefix capacity", () => {
  resetBridgeAuthStats();
  const store = fakeMetaStore();
  const baseMs = 1_000_000;
  const tokens: string[] = [];

  for (let i = 0; i < MAX_META_SESSIONS_PER_PREFIX + 4; i += 1) {
    tokens.push(issueResumeToken(store, BINDING_A, baseMs + i));
  }

  const latest = tokens[tokens.length - 1]!;
  assert.equal(checkResumeToken(store, latest, BINDING_A, baseMs + 500), true);
  assert.equal(checkResumeToken(store, latest, BINDING_B, baseMs + 500), false);
  assert.equal(checkResumeToken(store, latest, BINDING_A, baseMs + RESUME_TOKEN_TTL_MS + 10_000), false);
  assert.equal(checkResumeToken(store, "not-a-valid-token", BINDING_A, baseMs + 500), false);

  const stats = bridgeAuthStats();
  assert.equal(stats.resumeTokensIssued, MAX_META_SESSIONS_PER_PREFIX + 4);
  assert.equal(stats.resumeTokensValid, 1);
  assert.equal(stats.resumeTokensRejected, 3);
});

test("restoreVerifiedBridgePeer rejects unknown peer and non-finite clocks", async () => {
  resetBridgeAuthStats();
  const store = fakeMetaStore();
  const missing = await restoreVerifiedBridgePeer(store, BINDING_A, "0".repeat(64), 20_000);
  assert.equal(missing, null);
  const badClock = await restoreVerifiedBridgePeer(store, BINDING_A, "0".repeat(64), Number.NaN);
  assert.equal(badClock, null);
  assert.ok(bridgeAuthStats().peersRejected >= 2);
});
