import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  REBIND_RECORD_DOMAIN,
  rebindRecordCanonicalBytes,
  rebindRecordCountersignBytes,
  verifyRebindRecord,
  type SignedRebindRecord,
} from "../src/tenancy-registry.ts";

function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function makeBaseRecord(index: number): SignedRebindRecord {
  const suffix = index.toString(16).padStart(8, "0");
  return {
    rebindId: `rb-${suffix}`,
    bindingId: `bnd-${suffix}`,
    oldIrohId: `${"a".repeat(56)}${suffix}`,
    newIrohId: `${"b".repeat(56)}${suffix}`,
    effectiveAt: "2026-12-25T05:53:00.000Z",
    via: index % 2 === 0 ? "old-key-signature" : "delayed-rebind",
    serviceSignature: "0".repeat(128),
    newKeyCountersignature: "0".repeat(128),
  };
}

describe("tenancy-registry scale & cryptographic rebind invariants (0553z)", () => {
  it("produces collision-free length-prefixed canonical bytes across 200 distinct rebind records", () => {
    const seenCanonical = new Set<string>();
    const seenCountersign = new Set<string>();
    const domainBytes = new TextEncoder().encode(REBIND_RECORD_DOMAIN);

    for (let i = 0; i < 200; i++) {
      const rec = makeBaseRecord(i);
      const canonical = rebindRecordCanonicalBytes(rec);
      const countersign = rebindRecordCountersignBytes(rec);

      const view = new DataView(canonical.buffer, canonical.byteOffset, canonical.byteLength);
      assert.equal(view.getUint32(0, false), domainBytes.length);
      assert.deepEqual(canonical.slice(4, 4 + domainBytes.length), domainBytes);

      assert.ok(canonical.byteLength > countersign.byteLength);
      seenCanonical.add(toHex(canonical));
      seenCountersign.add(toHex(countersign));
    }

    assert.equal(seenCanonical.size, 200);
    assert.equal(seenCountersign.size, 200);
  });

  it("prevents field-boundary concatenation ambiguity in length-prefixed encoding", () => {
    const a: SignedRebindRecord = {
      ...makeBaseRecord(1),
      rebindId: "ab",
      bindingId: "c",
    };
    const b: SignedRebindRecord = {
      ...makeBaseRecord(1),
      rebindId: "a",
      bindingId: "bc",
    };
    assert.notEqual(toHex(rebindRecordCanonicalBytes(a)), toHex(rebindRecordCanonicalBytes(b)));
  });

  it("verifies dual Ed25519 signatures across a batch and rejects malformed/tampered records", async () => {
    const serviceKey = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
      "sign",
      "verify",
    ])) as CryptoKeyPair;
    const servicePub = new Uint8Array(await crypto.subtle.exportKey("raw", serviceKey.publicKey));

    const records = await Promise.all(
      Array.from({ length: 16 }, async (_, i) => {
        const newKey = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
          "sign",
          "verify",
        ])) as CryptoKeyPair;
        const newPubHex = toHex(new Uint8Array(await crypto.subtle.exportKey("raw", newKey.publicKey)));
        const draft: SignedRebindRecord = {
          ...makeBaseRecord(i),
          newIrohId: newPubHex,
        };
        const svcSig = new Uint8Array(
          await crypto.subtle.sign("Ed25519", serviceKey.privateKey, rebindRecordCanonicalBytes(draft) as BufferSource),
        );
        const keySig = new Uint8Array(
          await crypto.subtle.sign("Ed25519", newKey.privateKey, rebindRecordCountersignBytes(draft) as BufferSource),
        );
        return {
          ...draft,
          serviceSignature: toHex(svcSig),
          newKeyCountersignature: toHex(keySig),
        };
      }),
    );

    const results = await Promise.all(records.map((rec) => verifyRebindRecord(servicePub, rec)));
    assert.ok(results.every((ok) => ok === true));

    // Fast-path malformed hex checks fail closed.
    assert.equal(await verifyRebindRecord(servicePub, { ...records[0], serviceSignature: "not-hex" }), false);
    assert.equal(
      await verifyRebindRecord(servicePub, { ...records[0], newKeyCountersignature: "0".repeat(126) }),
      false,
    );
    assert.equal(
      await verifyRebindRecord(servicePub, { ...records[0], newIrohId: records[0].newIrohId.toUpperCase() }),
      false,
    );

    // Tampered payload field fails service signature check.
    assert.equal(
      await verifyRebindRecord(servicePub, { ...records[0], effectiveAt: "2027-01-01T00:00:00.000Z" }),
      false,
    );

    // Swapping countersignature between two valid records fails verification.
    assert.equal(
      await verifyRebindRecord(servicePub, {
        ...records[0],
        newKeyCountersignature: records[1].newKeyCountersignature,
      }),
      false,
    );
  });
});
