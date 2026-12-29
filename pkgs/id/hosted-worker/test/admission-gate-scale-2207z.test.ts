import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  AdmissionGate,
  AdmissionRejection,
  MAX_CONTEXT_BYTES,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
  admissionContext,
  summarizeAdmissionBatch,
  type AdmissionBatchOutcome,
  type AdmissionRejectionClass,
} from "../src/admission-gate.ts";

describe("admission-gate scale & hardening (2207z)", () => {
  it("enforces visible-ASCII and MAX_CONTEXT_BYTES bounds on admissionContext", () => {
    const maxStr = "a".repeat(MAX_CONTEXT_BYTES);
    const ctx = admissionContext(maxStr, "tenant-1", "scope:write");
    assert.equal(ctx.principal.length, MAX_CONTEXT_BYTES);
    assert.equal(ctx.tenantScope, "tenant-1");

    const badValues = ["", "a".repeat(MAX_CONTEXT_BYTES + 1), "has space", "tab\there", "ctrl\x07", "non-ascii-é"];
    for (const bad of badValues) {
      assert.throws(
        () => admissionContext(bad, "tenant-1", "scope:write"),
        (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
      );
      assert.throws(
        () => admissionContext("user-1", bad, "scope:write"),
        (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
      );
      assert.throws(
        () => admissionContext("user-1", "tenant-1", bad),
        (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
      );
    }
  });

  it("isolates registered keys in StaticSignerDirectory and enforces ScopeBindingAuthorizer", () => {
    const dir = new StaticSignerDirectory();
    const raw = new Uint8Array(32).fill(0x42);
    dir.register("signer-b", raw);
    dir.register("signer-a", new Uint8Array(32).fill(0x11));
    raw.fill(0x00);

    assert.equal(dir.size(), 2);
    assert.equal(dir.has("signer-b"), true);
    assert.deepEqual(dir.signerIds(), ["signer-a", "signer-b"]);
    assert.equal(dir.keyFor("signer-b")?.[0], 0x42);
    assert.equal(dir.unregister("signer-a"), true);
    assert.equal(dir.unregister("signer-a"), false);
    assert.equal(dir.size(), 1);

    const auth = new ScopeBindingAuthorizer();
    const ctx = admissionContext("signer-b", "tenant-alpha", "rw");
    assert.doesNotThrow(() => auth.authorize(ctx, { domain: "doc", context: "tenant-alpha", signerId: "signer-b" }));
    assert.throws(
      () => auth.authorize(ctx, { domain: "doc", context: "tenant-beta", signerId: "signer-b" }),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "unauthorized",
    );
  });

  it("validates gate constructor/batch options and records pre-decode policy rejections", async () => {
    const dir = new StaticSignerDirectory();
    const auth = new ScopeBindingAuthorizer();
    assert.throws(() => new AdmissionGate({}, dir, auth, { maxKeyCacheSize: -1 }), RangeError);
    assert.throws(() => new AdmissionGate({}, dir, auth, { maxKeyCacheSize: 1.5 }), RangeError);
    assert.throws(() => new AdmissionGate({}, dir, auth, { maxEnvelopeBytes: -1 }), RangeError);

    const gate = new AdmissionGate({}, dir, auth, { maxKeyCacheSize: 4, maxEnvelopeBytes: 16 });
    const ctx = admissionContext("alice", "t1", "rw");

    await assert.rejects(() => gate.admitCanonicalBatch([], ctx, { concurrency: 0 }), RangeError);
    assert.deepEqual(await gate.admitCanonicalBatch([], ctx, { concurrency: 4 }), []);

    const oversized = new Uint8Array(32).fill(0xff);
    const batch = await gate.admitCanonicalBatch([oversized, oversized, new Uint8Array([0xff])], ctx, {
      concurrency: 2,
    });
    assert.equal(batch.length, 3);
    assert.equal(batch[0].ok, false);
    assert.equal(batch[0].ok ? "" : batch[0].error.rejectionClass, "policy");
    assert.equal(batch[2].ok, false);
    assert.equal(batch[2].ok ? "" : batch[2].error.rejectionClass, "malformed");

    const snap = gate.stats();
    assert.equal(snap.admitted, 0);
    assert.equal(snap.rejected, 3);
    assert.equal(snap.rejectionsByClass.policy, 2);
    assert.equal(snap.rejectionsByClass.malformed, 1);
    assert.equal(gate.keyCacheHitRate(), 0);

    gate.resetStats();
    assert.equal(gate.stats().rejected, 0);
    assert.equal(gate.stats().rejectionsByClass.policy, 0);
  });

  it("summarizes 5,000 mixed admission batch outcomes deterministically", () => {
    const empty = summarizeAdmissionBatch([]);
    assert.equal(empty.total, 0);
    assert.equal(empty.acceptanceRate, 0);

    const classes: AdmissionRejectionClass[] = [
      "malformed",
      "unsupported",
      "payload",
      "bad_signature",
      "signer_binding",
      "unauthorized",
      "policy",
    ];
    const outcomes: AdmissionBatchOutcome[] = [];
    for (let i = 0; i < 5000; i += 1) {
      if (i % 2 === 0) {
        outcomes.push({
          ok: true,
          receipt: {
            signerId: `s-${i}`,
            tenantScope: "t1",
            payloadLength: 64,
            payloadProfile: "atlas-chunk-sha256-utf8",
            payloadDigestHex: "0".repeat(64),
            envelopeDigestHex: "1".repeat(64),
          },
        });
      } else {
        const cls = classes[Math.floor(i / 2) % classes.length];
        outcomes.push({ ok: false, error: new AdmissionRejection(cls, `refused ${i}`) });
      }
    }
    const summary = summarizeAdmissionBatch(outcomes);
    assert.equal(summary.total, 5000);
    assert.equal(summary.admitted, 2500);
    assert.equal(summary.rejected, 2500);
    assert.equal(summary.acceptanceRate, 0.5);
    const sumByClass = Object.values(summary.rejectionsByClass).reduce((a, b) => a + b, 0);
    assert.equal(sumByClass, 2500);
  });
});
