import assert from "node:assert/strict";
import test from "node:test";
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

test("HOSTED_PRODUCTION_MODES and isSupportedProductionMode reject malformed or case-shifted modes", () => {
  assert.deepEqual([...HOSTED_PRODUCTION_MODES], ["signup", "migration"]);
  for (const mode of HOSTED_PRODUCTION_MODES) {
    assert.equal(isSupportedProductionMode(mode), true);
  }
  const invalidModes: unknown[] = [
    "",
    "SIGNUP",
    "Migration",
    " signup",
    "migration ",
    "billing",
    "export",
    null,
    undefined,
    0,
    true,
    {},
    ["signup"],
  ];
  for (const invalid of invalidModes) {
    assert.equal(isSupportedProductionMode(invalid), false);
  }
});

test("createProductionEnablement fails closed with 503 unvalidated_plan across 500 forged plans", () => {
  for (let i = 0; i < 500; i++) {
    const forgedPlan = Object.freeze({
      jurisdiction: i % 2 === 0 ? "us" : "eu",
      durableObjectBinding: `USER_DO_${i}`,
      bucket: Object.freeze({
        binding: `BLOBS_${i}`,
        bucketName: `blobs-bucket-${i}`,
        jurisdiction: i % 2 === 0 ? "us" : "eu",
      }),
    });
    assert.throws(
      () => createProductionEnablement(forgedPlan, ["signup"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unvalidated_plan",
    );
  }

  for (const primitive of [null, undefined, false, 0, "plan", Symbol("plan")]) {
    assert.throws(
      () => createProductionEnablement(primitive, ["migration"]),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unvalidated_plan",
    );
  }
});

test("non-throwing probes treat 1,000 forged enablement look-alikes as frozen production_disabled", () => {
  for (let i = 0; i < 1_000; i++) {
    const forged = Object.freeze({
      jurisdiction: i % 2 === 0 ? "us" : "eu",
      durableObjectBinding: "USER_DO",
      bucket: Object.freeze({ binding: "BLOBS_US", bucketName: `bucket-${i}`, jurisdiction: "us" }),
      modes: Object.freeze(["signup", "migration"]),
    });

    assert.equal(isProductionEnablement(forged), false);
    assert.equal(isProductionModeEnabled(forged, "signup"), false);
    assert.equal(isProductionModeEnabled(forged, "migration"), false);
    assert.equal(hasAnyProductionMode(forged), false);

    const summary = describeProductionEnablement(forged);
    assert.equal(Object.isFrozen(summary), true);
    assert.equal(Object.isFrozen(summary.enabledModes), true);
    assert.equal(Object.isFrozen(summary.disabledModes), true);
    assert.equal(summary.active, false);
    assert.equal(summary.jurisdiction, null);
    assert.equal(summary.durableObjectBinding, null);
    assert.equal(summary.bucketName, null);
    assert.deepEqual([...summary.enabledModes], []);
    assert.deepEqual([...summary.disabledModes], ["signup", "migration"]);

    const signupEval = evaluateProductionMode(forged, "signup");
    assert.equal(Object.isFrozen(signupEval), true);
    assert.deepEqual(signupEval, { mode: "signup", allowed: false, reason: "production_disabled" });

    const matrix = evaluateAllProductionModes(forged);
    assert.equal(Object.isFrozen(matrix), true);
    assert.deepEqual(matrix, [
      { mode: "signup", allowed: false, reason: "production_disabled" },
      { mode: "migration", allowed: false, reason: "production_disabled" },
    ]);
  }
});

test("requireProductionEnablement and requireAllProductionModes preserve fail-closed error precedence", () => {
  assert.throws(
    () => requireProductionEnablement(null, "signup"),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "production_disabled",
  );
  assert.throws(
    () => requireProductionEnablement({}, "migration"),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "production_disabled",
  );

  // Empty or non-array mode list fails before enablement check.
  assert.throws(
    () => requireAllProductionModes(null, []),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "no_enablement_mode",
  );
  assert.throws(
    () => requireAllProductionModes(null, null as unknown as readonly string[]),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "no_enablement_mode",
  );

  // Unknown mode fails before enablement check.
  assert.throws(
    () => requireAllProductionModes(null, ["signup", "invalid_mode"]),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "unknown_enablement_mode",
  );

  // Valid mode list fails closed on unissued enablement.
  assert.throws(
    () => requireAllProductionModes({ modes: ["signup", "migration"] }, ["signup", "migration"]),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "production_disabled",
  );
});
