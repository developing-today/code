// Scale, telemetry, and policy-bound regression tests for AdmissionGate (#10275).
import { test } from "node:test";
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
} from "../src/admission-gate.ts";

test("admissionContext enforces visible-ASCII and MAX_CONTEXT_BYTES bounds", () => {
  const maxValid = "a".repeat(MAX_CONTEXT_BYTES);
  const ctx = admissionContext(maxValid, "tenant-alpha", "scope:write");
  assert.equal(ctx.principal, maxValid);
  assert.equal(ctx.tenantScope, "tenant-alpha");
  assert.equal(ctx.authorizationScope, "scope:write");

  assert.throws(
    () => admissionContext("", "tenant-alpha", "scope:write"),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
  );
  assert.throws(
    () => admissionContext("a".repeat(MAX_CONTEXT_BYTES + 1), "tenant-alpha", "scope:write"),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
  );
  assert.throws(
    () => admissionContext("user with space", "tenant-alpha", "scope:write"),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
  );
});

test("StaticSignerDirectory manages isolated copies, sorted IDs, and unregistration", () => {
  const dir = new StaticSignerDirectory();
  const raw = new Uint8Array(32).fill(7);
  dir.register("signer-b", raw);
  raw[0] = 99;
  assert.equal(dir.keyFor("signer-b")?.[0], 7);

  dir.register("signer-a", new Uint8Array(32).fill(1));
  assert.equal(dir.size(), 2);
  assert.equal(dir.has("signer-a"), true);
  assert.deepEqual(dir.signerIds(), ["signer-a", "signer-b"]);

  assert.equal(dir.unregister("signer-b"), true);
  assert.equal(dir.unregister("signer-b"), false);
  assert.equal(dir.size(), 1);
  assert.deepEqual(dir.signerIds(), ["signer-a"]);
});

test("ScopeBindingAuthorizer refuses cross-tenant scope mismatch", () => {
  const authorizer = new ScopeBindingAuthorizer();
  const ctx = admissionContext("alice", "tenant-1", "write");
  authorizer.authorize(ctx, { domain: "id/doc", context: "tenant-1", signerId: "alice" });
  assert.throws(
    () => authorizer.authorize(ctx, { domain: "id/doc", context: "tenant-2", signerId: "alice" }),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "unauthorized",
  );
});

test("AdmissionGate validates constructor options and enforces maxEnvelopeBytes in batches", async () => {
  const dir = new StaticSignerDirectory();
  const auth = new ScopeBindingAuthorizer();
  assert.throws(() => new AdmissionGate({}, dir, auth, { maxKeyCacheSize: -1 }), RangeError);
  assert.throws(() => new AdmissionGate({}, dir, auth, { maxEnvelopeBytes: -5 }), RangeError);

  const gate = new AdmissionGate({}, dir, auth, { maxKeyCacheSize: 16, maxEnvelopeBytes: 8 });
  const ctx = admissionContext("alice", "tenant-1", "write");

  assert.equal(gate.keyCacheHitRate(), 0);
  assert.deepEqual(gate.keyCacheStats(), {
    size: 0,
    maxSize: 16,
    hits: 0,
    misses: 0,
    evictions: 0,
    coalescedImports: 0,
  });

  await assert.rejects(() => gate.admitCanonicalBatch([], ctx, { concurrency: 0 }), RangeError);
  assert.deepEqual(await gate.admitCanonicalBatch([], ctx), []);

  const oversized = [new Uint8Array(16).fill(1), new Uint8Array(32).fill(2)];
  const outcomes = await gate.admitCanonicalBatch(oversized, ctx, { concurrency: 2 });
  assert.equal(outcomes.length, 2);
  for (const outcome of outcomes) {
    assert.equal(outcome.ok, false);
    if (!outcome.ok) assert.equal(outcome.error.rejectionClass, "policy");
  }

  const summary = summarizeAdmissionBatch(outcomes);
  assert.equal(summary.total, 2);
  assert.equal(summary.admitted, 0);
  assert.equal(summary.rejected, 2);
  assert.equal(summary.acceptanceRate, 0);
  assert.equal(summary.rejectionsByClass.policy, 2);

  assert.equal(gate.stats().rejected, 2);
  assert.equal(gate.stats().rejectionsByClass.policy, 2);
  gate.resetStats();
  assert.equal(gate.stats().rejected, 0);
  gate.clearKeyCache();
  gate.resetKeyCacheStats();
  assert.equal(gate.evictKey(new Uint8Array(32)), false);
});

test("summarizeAdmissionBatch handles empty and mixed outcomes", () => {
  const empty = summarizeAdmissionBatch([]);
  assert.equal(empty.total, 0);
  assert.equal(empty.acceptanceRate, 0);

  const mixed: AdmissionBatchOutcome[] = [
    {
      ok: true,
      receipt: {
        signerId: "alice",
        tenantScope: "tenant-1",
        payloadLength: 5,
        payloadProfile: "atlas-chunk-sha256-utf8",
        payloadDigestHex: "00".repeat(32),
        envelopeDigestHex: "11".repeat(32),
      },
    },
    { ok: false, error: new AdmissionRejection("bad_signature", "mismatch") },
  ];
  const summary = summarizeAdmissionBatch(mixed);
  assert.equal(summary.total, 2);
  assert.equal(summary.admitted, 1);
  assert.equal(summary.rejected, 1);
  assert.equal(summary.acceptanceRate, 0.5);
  assert.equal(summary.rejectionsByClass.bad_signature, 1);
});
