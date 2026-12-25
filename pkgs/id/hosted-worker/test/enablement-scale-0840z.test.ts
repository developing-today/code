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
import { FailClosed } from "../src/routing.ts";

describe("enablement: fail-closed authority against forged plans and enablements", () => {
  it("recognizes only canonical hosted production modes", () => {
    assert.deepEqual([...HOSTED_PRODUCTION_MODES], ["signup", "migration"]);
    assert.equal(isSupportedProductionMode("signup"), true);
    assert.equal(isSupportedProductionMode("migration"), true);
    assert.equal(isSupportedProductionMode("export"), false);
    assert.equal(isSupportedProductionMode(null), false);
    assert.equal(isSupportedProductionMode(42), false);
  });

  it("refuses forged look-alike plans in createProductionEnablement with 503 unvalidated_plan", () => {
    const forgedPlan = {
      jurisdiction: "us",
      durableObjectBinding: "USER_DO",
      bucket: { binding: "BLOBS_US", bucketName: "blobs-us", jurisdiction: "us" },
    };
    assert.throws(
      () => createProductionEnablement(forgedPlan, ["signup"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unvalidated_plan",
    );
    assert.throws(
      () => createProductionEnablement(null, ["signup"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unvalidated_plan",
    );
  });

  it("treats forged look-alike enablement objects as inactive across all non-throwing probes", () => {
    const forgedEnablement = Object.freeze({
      jurisdiction: "us",
      durableObjectBinding: "USER_DO",
      bucket: Object.freeze({ binding: "BLOBS_US", bucketName: "blobs-us", jurisdiction: "us" }),
      modes: Object.freeze(["signup", "migration"]),
    });

    assert.equal(isProductionEnablement(forgedEnablement), false);
    assert.equal(isProductionModeEnabled(forgedEnablement, "signup"), false);
    assert.equal(hasAnyProductionMode(forgedEnablement), false);

    const summary = describeProductionEnablement(forgedEnablement);
    assert.equal(Object.isFrozen(summary), true);
    assert.equal(summary.active, false);
    assert.equal(summary.jurisdiction, null);
    assert.deepEqual([...summary.enabledModes], []);
    assert.deepEqual([...summary.disabledModes], ["signup", "migration"]);

    const single = evaluateProductionMode(forgedEnablement, "signup");
    assert.equal(single.allowed, false);
    assert.equal(single.reason, "production_disabled");

    const matrix = evaluateAllProductionModes(forgedEnablement);
    assert.equal(Object.isFrozen(matrix), true);
    assert.equal(matrix.length, 2);
    assert.equal(matrix[0]?.mode, "signup");
    assert.equal(matrix[0]?.reason, "production_disabled");
    assert.equal(matrix[1]?.mode, "migration");
    assert.equal(matrix[1]?.reason, "production_disabled");
  });

  it("enforces fail-closed errors in requireProductionEnablement and requireAllProductionModes", () => {
    assert.throws(
      () => requireProductionEnablement(undefined, "signup"),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "production_disabled",
    );
    assert.throws(
      () => requireAllProductionModes(undefined, []),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "no_enablement_mode",
    );
    assert.throws(
      () => requireAllProductionModes(undefined, ["bogus"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unknown_enablement_mode",
    );
    assert.throws(
      () => requireAllProductionModes(undefined, ["signup", "migration"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "production_disabled",
    );
  });
});
