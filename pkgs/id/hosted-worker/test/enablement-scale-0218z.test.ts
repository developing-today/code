import test from "node:test";
import assert from "node:assert/strict";

import {
  HOSTED_PRODUCTION_MODES,
  createProductionEnablement,
  describeProductionEnablement,
  evaluateAllProductionModes,
  evaluateProductionMode,
  hasAnyProductionMode,
  isProductionEnablement,
  isProductionModeEnabled,
  isSupportedProductionMode,
  requireAllProductionModes,
  requireProductionEnablement,
} from "../src/enablement.ts";
import { validateEnablement, type AccountEvidence, type EnablementConfig } from "../src/provisioning.ts";
import { isFailClosed } from "../src/routing.ts";

function makeValidatedPlan() {
  const config: EnablementConfig = {
    jurisdiction: "eu",
    restrictedNamespace: true,
    durableObjectBinding: "USERS",
    bucket: {
      binding: "BLOBS_EU",
      bucketName: "id-blobs-eu-prod",
      declaredJurisdiction: "eu",
    },
  };
  const evidence: AccountEvidence = {
    jurisdictions: {
      eu: {
        durableObjects: "supported",
        runtimeTypes: "supported",
      },
    },
    buckets: [
      {
        bucketName: "id-blobs-eu-prod",
        actualJurisdiction: "eu",
      },
    ],
  };
  return validateEnablement(config, evidence);
}

test("createProductionEnablement rejects forged plans and invalid modes fail-closed", () => {
  const realPlan = makeValidatedPlan();
  const forgedPlan = {
    jurisdiction: realPlan.jurisdiction,
    durableObjectBinding: realPlan.durableObjectBinding,
    bucket: { ...realPlan.bucket },
  };

  assert.throws(
    () => createProductionEnablement(forgedPlan, ["signup"]),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "unvalidated_plan",
  );
  assert.throws(
    () => createProductionEnablement(realPlan, []),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "no_enablement_mode",
  );
  assert.throws(
    () => createProductionEnablement(realPlan, ["signup", "bogus"]),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "unknown_enablement_mode",
  );

  assert.equal(isSupportedProductionMode("signup"), true);
  assert.equal(isSupportedProductionMode("migration"), true);
  assert.equal(isSupportedProductionMode("admin"), false);
});

test("issued enablement enforces per-mode authority and resists structural forgery", () => {
  const realPlan = makeValidatedPlan();
  const signupOnly = createProductionEnablement(realPlan, ["signup"]);
  const forgedEnablement = {
    jurisdiction: signupOnly.jurisdiction,
    durableObjectBinding: signupOnly.durableObjectBinding,
    bucket: { ...signupOnly.bucket },
    modes: ["signup", "migration"],
  };

  assert.equal(isProductionEnablement(signupOnly), true);
  assert.equal(isProductionEnablement(forgedEnablement), false);
  assert.equal(hasAnyProductionMode(signupOnly), true);
  assert.equal(hasAnyProductionMode(forgedEnablement), false);

  assert.equal(isProductionModeEnabled(signupOnly, "signup"), true);
  assert.equal(isProductionModeEnabled(signupOnly, "migration"), false);
  assert.equal(requireProductionEnablement(signupOnly, "signup"), signupOnly);

  assert.throws(
    () => requireProductionEnablement(signupOnly, "migration"),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "mode_not_enabled",
  );
  assert.throws(
    () => requireProductionEnablement(forgedEnablement, "signup"),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "production_disabled",
  );
  assert.throws(
    () => requireAllProductionModes(signupOnly, ["signup", "migration"]),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "mode_not_enabled",
  );

  const summary = describeProductionEnablement(signupOnly);
  assert.equal(summary.active, true);
  assert.equal(summary.jurisdiction, "eu");
  assert.equal(summary.bucketName, "id-blobs-eu-prod");
  assert.deepEqual(summary.enabledModes, ["signup"]);
  assert.deepEqual(summary.disabledModes, ["migration"]);

  const forgedSummary = describeProductionEnablement(forgedEnablement);
  assert.equal(forgedSummary.active, false);
  assert.deepEqual(forgedSummary.enabledModes, []);
  assert.deepEqual(forgedSummary.disabledModes, [...HOSTED_PRODUCTION_MODES]);

  assert.deepEqual(evaluateProductionMode(signupOnly, "signup"), {
    mode: "signup",
    allowed: true,
    reason: "enabled",
  });
  assert.deepEqual(evaluateProductionMode(signupOnly, "migration"), {
    mode: "migration",
    allowed: false,
    reason: "mode_not_enabled",
  });
  const matrix = evaluateAllProductionModes(forgedEnablement);
  assert.equal(matrix.length, HOSTED_PRODUCTION_MODES.length);
  for (const row of matrix) {
    assert.equal(row.allowed, false);
    assert.equal(row.reason, "production_disabled");
  }
});
