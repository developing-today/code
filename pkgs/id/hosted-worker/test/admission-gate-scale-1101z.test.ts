// Scale, boundary, and batch-telemetry tests for AdmissionGate (#5199).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  AdmissionRejection,
  MAX_CONTEXT_BYTES,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
  admissionContext,
  summarizeAdmissionBatch,
  type AdmissionBatchOutcome,
  type AdmissionReceipt,
  type AdmissionRejectionClass,
} from "../src/admission-gate.ts";

test("admissionContext enforces 1..255 visible ASCII bounds across all three fields", () => {
  const maxVisible = "a".repeat(MAX_CONTEXT_BYTES);
  const ctx = admissionContext("principal-1", maxVisible, "!~scope_09");
  assert.equal(ctx.principal, "principal-1");
  assert.equal(ctx.tenantScope.length, MAX_CONTEXT_BYTES);
  assert.equal(ctx.authorizationScope, "!~scope_09");

  const badValues = [
    "",
    "a".repeat(MAX_CONTEXT_BYTES + 1),
    "has space",
    "ctrl\u001fchar",
    "del\u007fchar",
    "non-ascii-\u00e9",
  ];
  for (const bad of badValues) {
    assert.throws(
      () => admissionContext(bad, "tenant", "auth"),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
    assert.throws(
      () => admissionContext("principal", bad, "auth"),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
    assert.throws(
      () => admissionContext("principal", "tenant", bad),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
  }
});

test("StaticSignerDirectory isolates key buffers and scales cleanly across 500 signers", () => {
  const dir = new StaticSignerDirectory();
  assert.equal(dir.size(), 0);
  assert.deepEqual(dir.signerIds(), []);

  const raw = new Uint8Array([1, 2, 3, 4]);
  dir.register("signer-000", raw);
  raw[0] = 0xff;
  assert.deepEqual(dir.keyFor("signer-000"), new Uint8Array([1, 2, 3, 4]));

  for (let i = 1; i < 500; i++) {
    const id = `signer-${String(i).padStart(3, "0")}`;
    dir.register(id, new Uint8Array([i & 0xff, (i >> 8) & 0xff, 0xaa, 0xbb]));
  }
  assert.equal(dir.size(), 500);
  assert.equal(dir.has("signer-499"), true);
  assert.equal(dir.has("signer-missing"), false);

  const ids = dir.signerIds();
  assert.equal(ids.length, 500);
  assert.equal(ids[0], "signer-000");
  assert.equal(ids[499], "signer-499");

  assert.equal(dir.unregister("signer-250"), true);
  assert.equal(dir.unregister("signer-250"), false);
  assert.equal(dir.size(), 499);
});

test("ScopeBindingAuthorizer admits exact tenantScope matches and rejects mismatches", () => {
  const authorizer = new ScopeBindingAuthorizer();
  const ctx = admissionContext("user:alice", "tenant:alpha", "write:events");

  assert.doesNotThrow(() =>
    authorizer.authorize(ctx, { domain: "atlas", context: "tenant:alpha", signerId: "signer-1" }),
  );

  assert.throws(
    () => authorizer.authorize(ctx, { domain: "atlas", context: "tenant:beta", signerId: "signer-1" }),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "unauthorized",
  );
});

test("summarizeAdmissionBatch aggregates acceptance rate and all seven rejection classes", () => {
  const empty = summarizeAdmissionBatch([]);
  assert.equal(empty.total, 0);
  assert.equal(empty.admitted, 0);
  assert.equal(empty.rejected, 0);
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
  const sampleReceipt: AdmissionReceipt = {
    signerId: "signer-1",
    tenantScope: "tenant:alpha",
    payloadLength: 64,
    payloadProfile: "atlas-chunk-sha256-utf8",
    payloadDigestHex: "00".repeat(32),
    envelopeDigestHex: "11".repeat(32),
  };

  const outcomes: AdmissionBatchOutcome[] = [];
  for (let i = 0; i < 1000; i++) {
    if (i % 5 === 0) {
      const cls = classes[(i / 5) % classes.length];
      outcomes.push({ ok: false, error: new AdmissionRejection(cls, `rejected ${cls}`) });
    } else {
      outcomes.push({ ok: true, receipt: sampleReceipt });
    }
  }

  const summary = summarizeAdmissionBatch(outcomes);
  assert.equal(summary.total, 1000);
  assert.equal(summary.admitted, 800);
  assert.equal(summary.rejected, 200);
  assert.equal(summary.acceptanceRate, 0.8);

  const rejectionSum = Object.values(summary.rejectionsByClass).reduce((a, b) => a + b, 0);
  assert.equal(rejectionSum, 200);
  for (const cls of classes) {
    assert.ok(summary.rejectionsByClass[cls] > 0, `expected non-zero count for ${cls}`);
  }
});
