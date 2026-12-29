import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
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

describe("enablement authority & fail-closed telemetry (1608z)", () => {
  const forgedPlan = {
    jurisdiction: "eu",
    durableObjectBinding: "USER_DO_EU",
    bucket: { binding: "BLOBS_EU", bucketName: "id-blobs-eu", jurisdiction: "eu" },
  };

  const forgedEnablement = {
    ...forgedPlan,
    modes: ["signup", "migration"],
  };

  it("refuses forged look-alike plans in createProductionEnablement with 503 unvalidated_plan", () => {
    assert.deepEqual([...HOSTED_PRODUCTION_MODES], ["signup", "migration"]);
    assert.equal(isSupportedProductionMode("signup"), true);
    assert.equal(isSupportedProductionMode("migration"), true);
    assert.equal(isSupportedProductionMode("admin"), false);
    assert.equal(isSupportedProductionMode(null), false);

    assert.throws(
      () => createProductionEnablement(forgedPlan, ["signup"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unvalidated_plan",
    );
    assert.throws(
      () => createProductionEnablement(null, ["signup"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unvalidated_plan",
    );
  });

  it("treats null, undefined, and forged enablement objects as production_disabled across all probes", () => {
    for (const candidate of [null, undefined, {}, forgedEnablement]) {
      assert.equal(isProductionEnablement(candidate), false);
      assert.equal(isProductionModeEnabled(candidate, "signup"), false);
      assert.equal(isProductionModeEnabled(candidate, "migration"), false);
      assert.equal(hasAnyProductionMode(candidate), false);

      const summary = describeProductionEnablement(candidate);
      assert.equal(Object.isFrozen(summary), true);
      assert.equal(summary.active, false);
      assert.equal(summary.jurisdiction, null);
      assert.equal(summary.durableObjectBinding, null);
      assert.equal(summary.bucketName, null);
      assert.deepEqual([...summary.enabledModes], []);
      assert.deepEqual([...summary.disabledModes], ["signup", "migration"]);

      const probe = evaluateProductionMode(candidate, "signup");
      assert.equal(Object.isFrozen(probe), true);
      assert.deepEqual(probe, { mode: "signup", allowed: false, reason: "production_disabled" });

      const matrix = evaluateAllProductionModes(candidate);
      assert.equal(Object.isFrozen(matrix), true);
      assert.deepEqual(
        matrix.map((m) => ({ mode: m.mode, allowed: m.allowed, reason: m.reason })),
        [
          { mode: "signup", allowed: false, reason: "production_disabled" },
          { mode: "migration", allowed: false, reason: "production_disabled" },
        ],
      );

      assert.throws(
        () => requireProductionEnablement(candidate, "signup"),
        (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "production_disabled",
      );
    }
  });

  it("enforces non-empty and known modes in requireAllProductionModes", () => {
    assert.throws(
      () => requireAllProductionModes(forgedEnablement, []),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "no_enablement_mode",
    );
    assert.throws(
      () => requireAllProductionModes(forgedEnablement, ["signup", "bogus"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unknown_enablement_mode",
    );
    assert.throws(
      () => requireAllProductionModes(forgedEnablement, ["signup", "migration"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "production_disabled",
    );
  });
});
