import assert from "node:assert/strict";
import test from "node:test";
import {
  diagnoseEnablement,
  isValidatedEnablementPlan,
  validateEnablementBatch,
  type AccountEvidence,
} from "../src/provisioning.ts";

const FULL_EVIDENCE: AccountEvidence = {
  jurisdictions: {
    us: { durableObjects: "supported", runtimeTypes: "supported" },
    eu: { durableObjects: "supported", runtimeTypes: "supported" },
  },
  buckets: [
    { bucketName: "id-blobs-us", actualJurisdiction: "us" },
    { bucketName: "id-blobs-eu", actualJurisdiction: "eu" },
  ],
};

test("diagnoseEnablement surfaces all failing checks in one pass and issues registered plan on success", () => {
  const bad = diagnoseEnablement(
    {
      jurisdiction: "us",
      restrictedNamespace: false,
      durableObjectBinding: "",
      bucket: { binding: "BLOBS_EU", bucketName: "missing-bucket" },
    },
    FULL_EVIDENCE,
  );
  assert.equal(bad.ok, false);
  if (!bad.ok) {
    const codes = bad.failures.map((f) => f.code);
    assert.ok(codes.includes("unrestricted_fallback_forbidden"));
    assert.ok(codes.includes("missing_do_binding"));
    assert.ok(codes.includes("bucket_binding_mismatch"));
    assert.ok(codes.includes("bucket_unverified"));
  }

  const good = diagnoseEnablement(
    {
      jurisdiction: "us",
      restrictedNamespace: true,
      durableObjectBinding: "USERS",
      bucket: { binding: "BLOBS_US", bucketName: "id-blobs-us", declaredJurisdiction: "us" },
    },
    FULL_EVIDENCE,
  );
  assert.equal(good.ok, true);
  if (good.ok) {
    assert.equal(isValidatedEnablementPlan(good.plan), true);
  }
});

test("validateEnablementBatch rejects duplicate jurisdictions and partitions ready vs refused plans", () => {
  const report = validateEnablementBatch(
    [
      {
        jurisdiction: "us",
        restrictedNamespace: true,
        durableObjectBinding: "USERS",
        bucket: { binding: "BLOBS_US", bucketName: "id-blobs-us" },
      },
      {
        jurisdiction: "us",
        restrictedNamespace: true,
        durableObjectBinding: "USERS",
        bucket: { binding: "BLOBS_US", bucketName: "id-blobs-us" },
      },
      {
        jurisdiction: "fedramp",
        restrictedNamespace: true,
        durableObjectBinding: "USERS",
        bucket: { binding: "BLOBS_FEDRAMP", bucketName: "id-blobs-fedramp" },
      },
    ],
    FULL_EVIDENCE,
  );
  assert.equal(report.allReady, false);
  assert.equal(report.ready.length, 1);
  assert.equal(isValidatedEnablementPlan(report.ready[0]), true);
  assert.deepEqual(
    report.refused.map((r) => r.code),
    ["duplicate_jurisdiction", "jurisdiction_unverified"],
  );
});
