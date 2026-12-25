import { describe, it } from "node:test";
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
import { validateEnablement } from "../src/provisioning.ts";
import { FailClosed } from "../src/routing.ts";

function makeValidatedPlan() {
  return validateEnablement(
    {
      jurisdiction: "us",
      restrictedNamespace: true,
      durableObjectBinding: "USERS",
      bucket: {
        binding: "BLOBS_US",
        bucketName: "user-blobs-us",
        declaredJurisdiction: "us",
      },
    },
    {
      jurisdictions: {
        us: { durableObjects: "supported", runtimeTypes: "supported" },
      },
      buckets: [
        { bucketName: "user-blobs-us", actualJurisdiction: "us" },
      ],
    },
  );
}

describe("production enablement fail-closed authority and edge cases", () => {
  it("fails closed on unvalidated plans, empty mode lists, and unknown modes", () => {
    const plan = makeValidatedPlan();

    assert.throws(
      () => createProductionEnablement({ jurisdiction: "us" }, ["signup"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.reason === "unvalidated_plan",
    );

    assert.throws(
      () => createProductionEnablement(plan, []),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.reason === "no_enablement_mode",
    );

    assert.throws(
      () => createProductionEnablement(plan, ["signup", "canary"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.reason === "unknown_enablement_mode",
    );
  });

  it("canonicalizes, deduplicates, and freezes enabled modes", () => {
    assert.deepEqual(HOSTED_PRODUCTION_MODES, ["signup", "migration"]);
    const plan = makeValidatedPlan();
    const token = createProductionEnablement(plan, ["migration", "signup", "migration"]);

    assert.equal(isProductionEnablement(token), true);
    assert.equal(Object.isFrozen(token), true);
    assert.equal(isProductionModeEnabled(token, "signup"), true);
    assert.equal(isProductionModeEnabled(token, "migration"), true);
    assert.equal(hasAnyProductionMode(token), true);

    const summary = describeProductionEnablement(token);
    assert.equal(Object.isFrozen(summary), true);
    assert.equal(summary.active, true);
    assert.equal(summary.jurisdiction, "us");
    assert.equal(summary.durableObjectBinding, "USERS");
    assert.equal(summary.bucketName, "user-blobs-us");
    assert.deepEqual(summary.enabledModes, ["signup", "migration"]);
    assert.deepEqual(summary.disabledModes, []);
  });

  it("rejects forged plain objects that mimic ProductionEnablement shape", () => {
    const forged = {
      jurisdiction: "us",
      durableObjectBinding: "USERS",
      bucketName: "user-blobs-us",
      modes: ["signup", "migration"],
    };

    assert.equal(isProductionEnablement(forged), false);
    assert.equal(isProductionModeEnabled(forged, "signup"), false);
    assert.equal(hasAnyProductionMode(forged), false);

    assert.throws(
      () => requireProductionEnablement(forged, "signup"),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.reason === "production_disabled",
    );
  });

  it("enforces per-mode and multi-mode guards with deterministic evaluations", () => {
    const plan = makeValidatedPlan();
    const signupOnly = createProductionEnablement(plan, ["signup"]);

    assert.equal(requireProductionEnablement(signupOnly, "signup"), signupOnly);
    assert.throws(
      () => requireProductionEnablement(signupOnly, "migration"),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.reason === "mode_not_enabled",
    );
    assert.throws(
      () => requireAllProductionModes(signupOnly, ["signup", "migration"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.reason === "mode_not_enabled",
    );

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
    assert.deepEqual(evaluateAllProductionModes(signupOnly), [
      { mode: "signup", allowed: true, reason: "enabled" },
      { mode: "migration", allowed: false, reason: "mode_not_enabled" },
    ]);

    assert.deepEqual(evaluateAllProductionModes(null), [
      { mode: "signup", allowed: false, reason: "production_disabled" },
      { mode: "migration", allowed: false, reason: "production_disabled" },
    ]);
  });

  it("validates supported production mode predicates strictly", () => {
    assert.equal(isSupportedProductionMode("signup"), true);
    assert.equal(isSupportedProductionMode("migration"), true);
    assert.equal(isSupportedProductionMode("SIGNUP"), false);
    assert.equal(isSupportedProductionMode(""), false);
    assert.equal(isSupportedProductionMode(null), false);
    assert.equal(isSupportedProductionMode(123), false);
  });
});
