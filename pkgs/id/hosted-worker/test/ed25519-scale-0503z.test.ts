// Scale, LRU cache eviction, input guard, and concurrency tests for
// Ed25519 key derivation, hex encoding, and signature verification
// (Refs #9085, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  MAX_VERIFY_KEY_CACHE_ENTRIES,
  bytesToHex,
  clearVerifyKeyCache,
  hexToBytes,
  importIdKey,
  verifyEd25519,
  verifyKeyCacheSize,
} from "../src/ed25519.ts";

function seedFromIndex(index: number): Uint8Array {
  const seed = new Uint8Array(32);
  seed[0] = (index >>> 24) & 0xff;
  seed[1] = (index >>> 16) & 0xff;
  seed[2] = (index >>> 8) & 0xff;
  seed[3] = index & 0xff;
  for (let i = 4; i < 32; i += 1) {
    seed[i] = ((index * 31 + i * 17) & 0xff);
  }
  return seed;
}

test("bytesToHex and hexToBytes round-trip across boundary lengths and reject malformed hex", () => {
  assert.equal(bytesToHex(new Uint8Array(0)), "");
  assert.deepEqual(hexToBytes(""), new Uint8Array(0));

  for (let len = 1; len <= 64; len += 7) {
    const raw = new Uint8Array(len);
    for (let i = 0; i < len; i += 1) raw[i] = (i * 37 + len) & 0xff;
    const lower = bytesToHex(raw);
    assert.equal(lower.length, len * 2);
    assert.deepEqual(hexToBytes(lower), raw);
    if (lower !== lower.toUpperCase()) {
      assert.throws(() => hexToBytes(lower.toUpperCase()), /lowercase hex/);
    }
  }

  for (const bad of ["a", "abc", "0xdeadbeef", "zz", "00 11", "00\n11", "gg"]) {
    assert.throws(() => hexToBytes(bad), /hex/i, `expected rejection for ${JSON.stringify(bad)}`);
  }
});

test("importIdKey enforces 32-byte seed length and produces deterministic signatures", async () => {
  for (const badLen of [0, 1, 16, 31, 33, 64]) {
    await assert.rejects(
      () => importIdKey(new Uint8Array(badLen)),
      /an Ed25519 seed is 32 bytes/,
      `expected 32-byte seed error for length ${badLen}`,
    );
  }

  clearVerifyKeyCache();
  const seedA = seedFromIndex(101);
  const seedB = seedFromIndex(202);
  const keyA1 = await importIdKey(seedA);
  const keyA2 = await importIdKey(seedA);
  const keyB = await importIdKey(seedB);

  assert.equal(keyA1.publicHex, keyA2.publicHex);
  assert.equal(keyA1.publicHex.length, 64);
  assert.notEqual(keyA1.publicHex, keyB.publicHex);

  const msg = new TextEncoder().encode("hosted-worker-ed25519-scale-0503z");
  const sig = await keyA1.sign(msg);
  assert.equal(sig.length, 64);
  assert.deepEqual(sig, await keyA2.sign(msg));

  assert.equal(await verifyEd25519(keyA1.publicRaw, sig, msg), true);
  assert.equal(verifyKeyCacheSize(), 1);

  const tamperedMsg = new Uint8Array(msg);
  tamperedMsg[0] ^= 0x01;
  assert.equal(await verifyEd25519(keyA1.publicRaw, sig, tamperedMsg), false);

  const tamperedSig = new Uint8Array(sig);
  tamperedSig[63] ^= 0x80;
  assert.equal(await verifyEd25519(keyA1.publicRaw, tamperedSig, msg), false);

  assert.equal(await verifyEd25519(keyB.publicRaw, sig, msg), false);
  assert.equal(verifyKeyCacheSize(), 2);
});

test("verifyEd25519 rejects malformed key or signature lengths without polluting verify cache", async () => {
  clearVerifyKeyCache();
  const msg = new Uint8Array([1, 2, 3, 4]);
  const validLenKey = new Uint8Array(32);
  const validLenSig = new Uint8Array(64);

  for (const keyLen of [0, 16, 31, 33, 64]) {
    assert.equal(await verifyEd25519(new Uint8Array(keyLen), validLenSig, msg), false);
  }
  for (const sigLen of [0, 32, 63, 65, 128]) {
    assert.equal(await verifyEd25519(validLenKey, new Uint8Array(sigLen), msg), false);
  }
  assert.equal(verifyKeyCacheSize(), 0);
});

test("verifyEd25519 LRU cache stays bounded at MAX_VERIFY_KEY_CACHE_ENTRIES under eviction", async () => {
  clearVerifyKeyCache();
  assert.equal(MAX_VERIFY_KEY_CACHE_ENTRIES, 1024);

  const msg = new TextEncoder().encode("lru-eviction-probe");
  const firstKey = await importIdKey(seedFromIndex(1));
  const firstSig = await firstKey.sign(msg);
  assert.equal(await verifyEd25519(firstKey.publicRaw, firstSig, msg), true);
  assert.equal(verifyKeyCacheSize(), 1);

  const dummySig = new Uint8Array(64);
  for (let i = 2; i <= MAX_VERIFY_KEY_CACHE_ENTRIES + 48; i += 1) {
    const rawPub = new Uint8Array(32);
    rawPub[0] = (i >>> 8) & 0xff;
    rawPub[1] = i & 0xff;
    rawPub[31] = 0x55;
    await verifyEd25519(rawPub, dummySig, msg);
  }

  assert.ok(
    verifyKeyCacheSize() <= MAX_VERIFY_KEY_CACHE_ENTRIES,
    `cache size ${verifyKeyCacheSize()} exceeded cap ${MAX_VERIFY_KEY_CACHE_ENTRIES}`,
  );

  // Re-verifying firstKey after eviction still succeeds cleanly.
  assert.equal(await verifyEd25519(firstKey.publicRaw, firstSig, msg), true);
  clearVerifyKeyCache();
  assert.equal(verifyKeyCacheSize(), 0);
});

test("verifyEd25519 handles concurrent verification bursts across shared and distinct keys", async () => {
  clearVerifyKeyCache();
  const keys = await Promise.all(
    Array.from({ length: 16 }, (_, idx) => importIdKey(seedFromIndex(5000 + idx))),
  );
  const payloads = keys.map((_, idx) => new TextEncoder().encode(`burst-message-${idx}`));
  const signatures = await Promise.all(keys.map((k, idx) => k.sign(payloads[idx])));

  const checks: Array<Promise<boolean>> = [];
  for (let round = 0; round < 4; round += 1) {
    for (let idx = 0; idx < keys.length; idx += 1) {
      checks.push(verifyEd25519(keys[idx].publicRaw, signatures[idx], payloads[idx]));
    }
  }
  const results = await Promise.all(checks);
  assert.equal(results.length, 64);
  assert.ok(results.every((ok) => ok === true));
  assert.equal(verifyKeyCacheSize(), 16);

  clearVerifyKeyCache();
  assert.equal(verifyKeyCacheSize(), 0);
});
