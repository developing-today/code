import assert from "node:assert/strict";
import test from "node:test";
import {
  diagnoseEnablement,
  isValidatedEnablementPlan,
  validateEnablement,
  validateEnablementBatch,
  type AccountEvidence,
  type EnablementConfig,
} from "../src/provisioning.ts";
import { FailClosed } from "../src/routing.ts";

const FLEET_EVIDENCE: AccountEvidence = {
  jurisdictions: {
    us: { durableObjects: "supported", runtimeTypes: "supported" },
    eu: { durableObjects: "supported", runtimeTypes: "supported" },
    fedramp: { durableObjects: "supported", runtimeTypes: "supported" },
  },
  buckets: [
    { bucketName: "id-blobs-us", actualJurisdiction: "us" },
    { bucketName: "id-blobs-eu", actualJurisdiction: "eu" },
    { bucketName: "id-blobs-fedramp", actualJurisdiction: "fedramp" },
  ],
};

function validConfig(jurisdiction: "us" | "eu" | "fedramp"): EnablementConfig {
  const binding =
    jurisdiction === "us" ? "BLOBS_US" : jurisdiction === "eu" ? "BLOBS_EU" : "BLOBS_FEDRAMP";
  return {
    jurisdiction,
    restrictedNamespace: true,
    durableObjectBinding: "USERS",
    bucket: {
      binding,
      bucketName: `id-blobs-${jurisdiction}`,
      declaredJurisdiction: jurisdiction,
    },
  };
}

test("validateEnablement freezes returned plan and rejects structural look-alikes", () => {
  const plan = validateEnablement(validConfig("us"), FLEET_EVIDENCE);
  assert.equal(isValidatedEnablementPlan(plan), true);
  assert.equal(Object.isFrozen(plan), true);
  assert.equal(Object.isFrozen(plan.bucket), true);

  const clone = {
    jurisdiction: plan.jurisdiction,
    durableObjectBinding: plan.durableObjectBinding,
    bucket: { ...plan.bucket },
  };
  assert.equal(isValidatedEnablementPlan(clone), false);
  assert.equal(isValidatedEnablementPlan(null), false);
  assert.equal(isValidatedEnablementPlan("us"), false);
});

test("validateEnablement fails closed on conflicting R2 read-backs and unavailable/unverified capabilities", () => {
  const conflictingEvidence: AccountEvidence = {
    jurisdictions: FLEET_EVIDENCE.jurisdictions,
    buckets: [
      { bucketName: "id-blobs-us", actualJurisdiction: "us" },
      { bucketName: "id-blobs-us", actualJurisdiction: "eu" },
    ],
  };
  assert.throws(
    () => validateEnablement(validConfig("us"), conflictingEvidence),
    (err: unknown) => err instanceof FailClosed && err.code === "bucket_unverified",
  );

  const nullReadback: AccountEvidence = {
    jurisdictions: FLEET_EVIDENCE.jurisdictions,
    buckets: [{ bucketName: "id-blobs-us", actualJurisdiction: null }],
  };
  assert.throws(
    () => validateEnablement(validConfig("us"), nullReadback),
    (err: unknown) => err instanceof FailClosed && err.code === "bucket_unverified",
  );

  const unavailableDo: AccountEvidence = {
    jurisdictions: { us: { durableObjects: "unavailable", runtimeTypes: "supported" } },
    buckets: FLEET_EVIDENCE.buckets,
  };
  assert.throws(
    () => validateEnablement(validConfig("us"), unavailableDo),
    (err: unknown) => err instanceof FailClosed && err.code === "jurisdiction_unavailable",
  );

  const unverifiedTypes: AccountEvidence = {
    jurisdictions: { us: { durableObjects: "supported", runtimeTypes: "unverified" } },
    buckets: FLEET_EVIDENCE.buckets,
  };
  assert.throws(
    () => validateEnablement(validConfig("us"), unverifiedTypes),
    (err: unknown) => err instanceof FailClosed && err.code === "runtime_types_unverified",
  );
});

test("diagnoseEnablement aggregates multiple evidence and bucket mismatches in one frozen pass", () => {
  const partialEvidence: AccountEvidence = {
    jurisdictions: {
      eu: { durableObjects: "unavailable", runtimeTypes: "unverified" },
    },
    buckets: [{ bucketName: "id-blobs-eu", actualJurisdiction: "us" }],
  };
  const diag = diagnoseEnablement(
    {
      jurisdiction: "eu",
      restrictedNamespace: true,
      durableObjectBinding: "USERS",
      bucket: { binding: "BLOBS_EU", bucketName: "id-blobs-eu", declaredJurisdiction: "us" },
    },
    partialEvidence,
  );
  assert.equal(diag.ok, false);
  if (diag.ok) return;
  assert.equal(Object.isFrozen(diag.failures), true);
  const codes = diag.failures.map((f) => f.code);
  assert.ok(codes.includes("jurisdiction_unavailable"));
  assert.ok(codes.includes("runtime_types_unverified"));
  assert.ok(codes.includes("bucket_jurisdiction_mismatch"));
});

test("validateEnablementBatch handles full fleet rollout, empty batch, and blank/duplicate jurisdictions", () => {
  const empty = validateEnablementBatch([], FLEET_EVIDENCE);
  assert.equal(empty.allReady, true);
  assert.equal(empty.ready.length, 0);
  assert.equal(empty.refused.length, 0);

  const fullFleet = validateEnablementBatch(
    [validConfig("us"), validConfig("eu"), validConfig("fedramp")],
    FLEET_EVIDENCE,
  );
  assert.equal(fullFleet.allReady, true);
  assert.equal(fullFleet.ready.length, 3);
  assert.equal(fullFleet.refused.length, 0);
  assert.ok(fullFleet.ready.every((plan) => isValidatedEnablementPlan(plan)));

  const mixed = validateEnablementBatch(
    [
      validConfig("eu"),
      { jurisdiction: "", restrictedNamespace: true, durableObjectBinding: "USERS" },
      validConfig("eu"),
    ],
    FLEET_EVIDENCE,
  );
  assert.equal(mixed.allReady, false);
  assert.equal(mixed.ready.length, 1);
  assert.deepEqual(
    mixed.refused.map((r) => ({ jurisdiction: r.jurisdiction, code: r.code })),
    [
      { jurisdiction: null, code: "missing_jurisdiction" },
      { jurisdiction: "eu", code: "duplicate_jurisdiction" },
    ],
  );
});
