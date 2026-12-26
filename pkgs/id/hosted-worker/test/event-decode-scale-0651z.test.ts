import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DOMAIN_TAG,
  MAX_AFTER,
  MAX_DECLARED_LENGTH,
  MAX_KIND_BYTES,
  MAX_SEQ,
  Malformed,
  decodeEvent,
  parseEvent,
  signEvent,
} from "../src/event.ts";
import { importIdKey } from "../src/ed25519.ts";

function makeSeed(tag: number): Uint8Array {
  const seed = new Uint8Array(32);
  for (let i = 0; i < 32; i++) {
    seed[i] = (tag * 53 + i * 13) & 0xff;
  }
  return seed;
}

function makeHash(tag: number): Uint8Array {
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) {
    out[i] = (tag * 29 + i * 7 + 1) & 0xff;
  }
  return out;
}

describe("signed event decode and boundary hardening", () => {
  it("exports stable protocol bounds", () => {
    assert.equal(DOMAIN_TAG, "id.events.v1");
    assert.equal(MAX_AFTER, 32);
    assert.equal(MAX_KIND_BYTES, 64);
    assert.equal(MAX_DECLARED_LENGTH, 512);
    assert.equal(MAX_SEQ, Number.MAX_SAFE_INTEGER);
  });

  it("round-trips seq=0 and backlinked seq=1 events through parseEvent and decodeEvent", async () => {
    const key = await importIdKey(makeSeed(1));
    const e0 = await signEvent(key, {
      seq: 0,
      kind: "custom.ping",
    });

    const parsed0 = parseEvent(e0.bytes);
    const decoded0 = await decodeEvent(e0.bytes);
    assert.equal(parsed0.id, e0.id);
    assert.equal(decoded0.id, e0.id);
    assert.equal(decoded0.authorHex, key.publicHex);
    assert.equal(decoded0.seq, 0);
    assert.equal(decoded0.backlink, null);
    assert.equal(decoded0.kind, "custom.ping");

    const e1 = await signEvent(key, {
      seq: 1,
      backlink: e0.idBytes,
      kind: "custom.pong",
      after: [e0.idBytes],
    });
    const decoded1 = await decodeEvent(e1.bytes);
    assert.equal(decoded1.seq, 1);
    assert.equal(decoded1.backlinkHex, e0.id);
    assert.deepEqual(decoded1.afterHex, [e0.id]);
  });

  it("rejects tampered signatures in decodeEvent while catching malformed CBOR in both paths", async () => {
    const key = await importIdKey(makeSeed(2));
    const signed = await signEvent(key, {
      seq: 0,
      kind: "custom.verify",
    });

    // Locate the 64-byte signature inside signed.bytes and flip one bit
    const tampered = new Uint8Array(signed.bytes);
    let sigOffset = -1;
    for (let i = 0; i <= tampered.length - signed.signature.length; i++) {
      let match = true;
      for (let j = 0; j < signed.signature.length; j++) {
        if (tampered[i + j] !== signed.signature[j]) {
          match = false;
          break;
        }
      }
      if (match) {
        sigOffset = i;
        break;
      }
    }
    assert.ok(sigOffset >= 0, "signature bytes should appear verbatim in encoded event");
    tampered[sigOffset] ^= 0x01;

    // Structural parse still succeeds on valid CBOR shape, but cryptographic decode fails closed
    const parsedTampered = parseEvent(tampered);
    assert.equal(parsedTampered.seq, 0);
    await assert.rejects(() => decodeEvent(tampered), Malformed);

    // Empty and truncated buffers fail in both parseEvent and decodeEvent
    assert.throws(() => parseEvent(new Uint8Array(0)), Malformed);
    await assert.rejects(() => decodeEvent(new Uint8Array(0)), Malformed);
    const truncated = signed.bytes.subarray(0, 12);
    assert.throws(() => parseEvent(truncated), Malformed);
    await assert.rejects(() => decodeEvent(truncated), Malformed);
  });

  it("enforces MAX_AFTER=32 boundary and rejects oversized after lists", async () => {
    const key = await importIdKey(makeSeed(3));
    const atLimit = Array.from({ length: MAX_AFTER }, (_, i) => makeHash(i + 1));

    const valid = await signEvent(key, {
      seq: 0,
      kind: "custom.after.limit",
      after: atLimit,
    });
    const decoded = await decodeEvent(valid.bytes);
    assert.equal(decoded.after.length, MAX_AFTER);

    const overLimit = Array.from({ length: MAX_AFTER + 1 }, (_, i) => makeHash(i + 1));
    await assert.rejects(
      () =>
        signEvent(key, {
          seq: 0,
          kind: "custom.after.over",
          after: overLimit,
        }),
      Malformed,
    );
  });

  it("verifies concurrent signed events across independent author keys cleanly", async () => {
    const keys = await Promise.all(
      Array.from({ length: 12 }, (_, idx) => importIdKey(makeSeed(20 + idx))),
    );
    const events = await Promise.all(
      keys.map((key, idx) =>
        signEvent(key, {
          seq: 0,
          kind: `custom.batch.${idx}`,
        }),
      ),
    );
    const decoded = await Promise.all(events.map((ev) => decodeEvent(ev.bytes)));
    const ids = new Set(decoded.map((ev) => ev.id));
    assert.equal(ids.size, keys.length);
    for (let i = 0; i < keys.length; i++) {
      assert.equal(decoded[i].authorHex, keys[i].publicHex);
      assert.equal(decoded[i].kind, `custom.batch.${i}`);
    }
  });
});
