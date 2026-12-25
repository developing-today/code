// Scale, LRU cache eviction, and canonicalization invariants for currency/crypto (#2298).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  bytesToHex,
  canonical,
  Ed25519Key,
  hexToBytes,
  intentHash,
  sha256Hex,
  signingPayload,
} from "../src/currency/crypto.ts";

test("Ed25519Key.verifyHex handles >256 distinct keys (LRU cache eviction) and uppercase hex normalization", async () => {
  // MAX_VERIFY_KEY_CACHE is 256; generate 270 keys to force LRU eviction and re-import.
  const count = 270;
  const keys = await Promise.all(Array.from({ length: count }, () => Ed25519Key.generate()));
  const messages = keys.map((_, i) => `currency-cache-probe-${i}`);
  const sigs = await Promise.all(keys.map((k, i) => k.signHex(messages[i])));

  // Populate cache past 256 entries.
  for (let i = 0; i < count; i++) {
    const ok = await Ed25519Key.verifyHex(keys[i].publicKeyHex, messages[i], sigs[i]);
    assert.equal(ok, true, `key ${i} should verify on initial pass`);
  }

  // Re-verify evicted early keys using uppercase hex to confirm case normalization + re-import.
  for (let i = 0; i < 20; i++) {
    const ok = await Ed25519Key.verifyHex(
      keys[i].publicKeyHex.toUpperCase(),
      messages[i],
      sigs[i].toUpperCase(),
    );
    assert.equal(ok, true, `evicted key ${i} should re-verify cleanly`);
  }

  // Wrong message or malformed key/signature lengths return false without throwing.
  assert.equal(await Ed25519Key.verifyHex(keys[0].publicKeyHex, "tampered", sigs[0]), false);
  assert.equal(await Ed25519Key.verifyHex("deadbeef", messages[0], sigs[0]), false);
  assert.equal(await Ed25519Key.verifyHex(keys[0].publicKeyHex, messages[0], "abcd"), false);
  assert.equal(await Ed25519Key.verifyHex("z".repeat(64), messages[0], sigs[0]), false);
});

test("canonical() and intentHash() are invariant to nested object key order and undefined properties", async () => {
  const a = {
    z: 1,
    a: { d: true, b: [3, { y: "ok", x: null }], c: undefined },
    m: "hello",
    omitted: undefined,
  };
  const b = {
    m: "hello",
    a: { b: [3, { x: null, y: "ok" }], d: true },
    z: 1,
  };

  assert.equal(canonical(a), canonical(b));
  assert.equal(await intentHash(a), await intentHash(b));
  assert.equal(await sha256Hex(canonical(a)), await intentHash(b));
  assert.equal((await intentHash(a)).length, 64);
});

test("bytesToHex and hexToBytes round-trip all 256 byte values and reject malformed hex", () => {
  const allBytes = new Uint8Array(256);
  for (let i = 0; i < 256; i++) allBytes[i] = i;

  const lower = bytesToHex(allBytes);
  assert.equal(lower.length, 512);
  assert.deepEqual(hexToBytes(lower), allBytes);
  assert.deepEqual(hexToBytes(lower.toUpperCase()), allBytes);

  assert.throws(() => hexToBytes("abc"), RangeError);
  assert.throws(() => hexToBytes("0g"), RangeError);
  assert.throws(() => hexToBytes("zz"), RangeError);
});

test("signingPayload domain separation prevents cross-domain signature replay", async () => {
  const key = await Ed25519Key.generate();
  const record = { request_id: "r-1", from: "alice", to: "bob", amount: 500 };

  const intentPayload = signingPayload("currency-intent/v1", record);
  const receiptPayload = signingPayload("currency-receipt/v1", record);
  assert.notEqual(intentPayload, receiptPayload);

  const sig = await key.signHex(intentPayload);
  assert.equal(await Ed25519Key.verifyHex(key.publicKeyHex, intentPayload, sig), true);
  assert.equal(await Ed25519Key.verifyHex(key.publicKeyHex, receiptPayload, sig), false);
});
