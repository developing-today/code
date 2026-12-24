import { test } from "node:test";
import assert from "node:assert/strict";
import {
  AdmissionGate,
  AdmissionRejection,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
  admissionContext,
} from "../src/admission-gate.ts";

test("AdmissionGate validates maxEnvelopeBytes and tracks rejection classes", async () => {
  const dir = new StaticSignerDirectory();
  const authz = new ScopeBindingAuthorizer();

  assert.throws(
    () => new AdmissionGate({}, dir, authz, { maxEnvelopeBytes: -1 }),
    RangeError,
  );
  assert.throws(
    () => new AdmissionGate({}, dir, authz, { maxEnvelopeBytes: 1.5 }),
    RangeError,
  );

  const gate = new AdmissionGate({}, dir, authz, { maxEnvelopeBytes: 16 });
  const ctx = admissionContext("alice", "tenant-a", "write");

  // Oversized envelope is rejected in O(1) as policy before CBOR decode.
  await assert.rejects(
    () => gate.admitCanonical(new Uint8Array(32), ctx),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "policy",
  );

  // Small invalid CBOR is rejected as malformed.
  await assert.rejects(
    () => gate.admitCanonical(new Uint8Array([0xff]), ctx),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
  );

  const snap = gate.stats();
  assert.equal(snap.admitted, 0);
  assert.equal(snap.rejected, 2);
  assert.equal(snap.rejectionsByClass.policy, 1);
  assert.equal(snap.rejectionsByClass.malformed, 1);
  assert.equal(snap.rejectionsByClass.bad_signature, 0);

  gate.resetStats();
  const cleared = gate.stats();
  assert.equal(cleared.rejected, 0);
  assert.equal(cleared.rejectionsByClass.policy, 0);
  assert.equal(cleared.rejectionsByClass.malformed, 0);
});
