import { test } from "node:test";
import assert from "node:assert/strict";
import { bytesToHex, Ed25519Key, hexToBytes, signingPayload } from "../src/currency/crypto.ts";

test("bytesToHex and hexToBytes round-trip and reject malformed hex", () => {
  const bytes = new Uint8Array([0x00, 0x0f, 0x10, 0xab, 0xcd, 0xff]);
  const hex = bytesToHex(bytes);
  assert.equal(hex, "000f10abcdff");
  assert.deepEqual(hexToBytes(hex), bytes);
  assert.deepEqual(hexToBytes(hex.toUpperCase()), bytes);
  assert.throws(() => hexToBytes("abc"), RangeError);
  assert.throws(() => hexToBytes("zzzz"), RangeError);
  assert.throws(() => hexToBytes("0g"), RangeError);
});

test("Ed25519Key.verifyHex caches imported keys and rejects invalid lengths or characters", async () => {
  const key = await Ed25519Key.generate();
  const payload = signingPayload("transfer", { amount: 42, from: "alice", to: "bob" });
  const sig = await key.signHex(payload);

  assert.equal(await Ed25519Key.verifyHex(key.publicKeyHex, payload, sig), true);
  assert.equal(await Ed25519Key.verifyHex(key.publicKeyHex.toUpperCase(), payload, sig.toUpperCase()), true);
  assert.equal(await Ed25519Key.verifyHex(key.publicKeyHex, payload + "!", sig), false);
  assert.equal(await Ed25519Key.verifyHex("deadbeef", payload, sig), false);
  assert.equal(await Ed25519Key.verifyHex(key.publicKeyHex, payload, "deadbeef"), false);
  assert.equal(await Ed25519Key.verifyHex("z".repeat(64), payload, sig), false);
  assert.equal(await Ed25519Key.verifyHex(key.publicKeyHex, payload, "z".repeat(128)), false);
});
