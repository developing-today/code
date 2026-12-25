import { beforeEach, describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  MAX_VERIFY_KEY_CACHE_ENTRIES,
  bytesToHex,
  clearVerifyKeyCache,
  hexToBytes,
  importIdKey,
  verifyEd25519,
  verifyKeyCacheSize,
} from "../src/ed25519.ts";

function makeSeed(tag: number): Uint8Array {
  const seed = new Uint8Array(32);
  for (let i = 0; i < 32; i++) {
    seed[i] = (tag * 31 + i * 17) & 0xff;
  }
  return seed;
}

describe("ed25519 verification cache and concurrency edge cases", () => {
  beforeEach(() => {
    clearVerifyKeyCache();
  });

  it("rejects non-32-byte seeds and produces lowercase 64-char hex public keys", async () => {
    await assert.rejects(() => importIdKey(new Uint8Array(0)));
    await assert.rejects(() => importIdKey(new Uint8Array(31)));
    await assert.rejects(() => importIdKey(new Uint8Array(33)));

    const key = await importIdKey(makeSeed(1));
    assert.equal(key.publicRaw.length, 32);
    assert.equal(key.publicHex.length, 64);
    assert.equal(key.publicHex, bytesToHex(key.publicRaw));
    assert.deepEqual(hexToBytes(key.publicHex), key.publicRaw);
  });

  it("returns false for invalid lengths or tampered bytes without polluting the key cache", async () => {
    const key = await importIdKey(makeSeed(2));
    const msg = new TextEncoder().encode("hosted-worker-cache-check");
    const sig = await key.sign(msg);

    assert.equal(await verifyEd25519(new Uint8Array(0), sig, msg), false);
    assert.equal(await verifyEd25519(new Uint8Array(31), sig, msg), false);
    assert.equal(await verifyEd25519(new Uint8Array(33), sig, msg), false);
    assert.equal(await verifyEd25519(key.publicRaw, new Uint8Array(63), msg), false);
    assert.equal(await verifyEd25519(key.publicRaw, new Uint8Array(65), msg), false);
    assert.equal(verifyKeyCacheSize(), 0);

    const tamperedMsg = new Uint8Array(msg);
    tamperedMsg[0] ^= 0x01;
    assert.equal(await verifyEd25519(key.publicRaw, sig, tamperedMsg), false);

    const tamperedSig = new Uint8Array(sig);
    tamperedSig[sig.length - 1] ^= 0x80;
    assert.equal(await verifyEd25519(key.publicRaw, tamperedSig, msg), false);
  });

  it("caches verified public keys idempotently and resets cleanly on clearVerifyKeyCache", async () => {
    const key = await importIdKey(makeSeed(3));
    const msgA = new TextEncoder().encode("msg-a");
    const msgB = new TextEncoder().encode("msg-b");
    const sigA = await key.sign(msgA);
    const sigB = await key.sign(msgB);

    assert.equal(verifyKeyCacheSize(), 0);
    assert.equal(await verifyEd25519(key.publicRaw, sigA, msgA), true);
    assert.equal(verifyKeyCacheSize(), 1);
    assert.equal(await verifyEd25519(key.publicRaw, sigB, msgB), true);
    assert.equal(verifyKeyCacheSize(), 1);

    clearVerifyKeyCache();
    assert.equal(verifyKeyCacheSize(), 0);
  });

  it("handles concurrent verifications across distinct keys within the LRU bound", async () => {
    assert.equal(MAX_VERIFY_KEY_CACHE_ENTRIES, 1024);

    const count = 32;
    const keys = await Promise.all(
      Array.from({ length: count }, (_, idx) => importIdKey(makeSeed(10 + idx))),
    );
    const payloads = keys.map((_, idx) => new TextEncoder().encode(`concurrent-msg-${idx}`));
    const sigs = await Promise.all(keys.map((k, idx) => k.sign(payloads[idx])));

    const results = await Promise.all(
      keys.map((k, idx) => verifyEd25519(k.publicRaw, sigs[idx], payloads[idx])),
    );
    assert.equal(results.every(Boolean), true);
    assert.equal(verifyKeyCacheSize(), count);
    assert.ok(verifyKeyCacheSize() <= MAX_VERIFY_KEY_CACHE_ENTRIES);
  });

  it("round-trips empty and arbitrary byte arrays through bytesToHex and hexToBytes", () => {
    assert.equal(bytesToHex(new Uint8Array(0)), "");
    assert.deepEqual(hexToBytes(""), new Uint8Array(0));

    const sample = makeSeed(99);
    assert.deepEqual(hexToBytes(bytesToHex(sample)), sample);
  });
});
