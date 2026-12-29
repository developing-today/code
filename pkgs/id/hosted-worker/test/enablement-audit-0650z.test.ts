import { test } from "node:test";
import assert from "node:assert/strict";
import {
  describeProductionEnablement,
  isSupportedProductionMode,
  requireAllProductionModes,
} from "../src/enablement.ts";
import { FailClosed } from "../src/routing.ts";

test("isSupportedProductionMode validates known hosted production modes", () => {
  assert.equal(isSupportedProductionMode("signup"), true);
  assert.equal(isSupportedProductionMode("migration"), true);
  assert.equal(isSupportedProductionMode("deploy"), false);
  assert.equal(isSupportedProductionMode(null), false);
});

test("describeProductionEnablement refuses forged look-alike objects without leaking authority", () => {
  const forged = {
    jurisdiction: "us",
    durableObjectBinding: "USERS",
    bucket: { binding: "BLOBS_US", bucketName: "id-blobs-us", jurisdiction: "us" },
    modes: ["signup", "migration"],
  };
  const summary = describeProductionEnablement(forged);
  assert.equal(summary.active, false);
  assert.equal(summary.jurisdiction, null);
  assert.deepEqual(summary.enabledModes, []);
  assert.deepEqual(summary.disabledModes, ["signup", "migration"]);
});

test("requireAllProductionModes fails closed on empty, unknown, or inactive enablement", () => {
  assert.throws(
    () => requireAllProductionModes(null, []),
    (err: unknown) => err instanceof FailClosed && err.code === "no_enablement_mode",
  );
  assert.throws(
    () => requireAllProductionModes(null, ["bogus"]),
    (err: unknown) => err instanceof FailClosed && err.code === "unknown_enablement_mode",
  );
  assert.throws(
    () => requireAllProductionModes(null, ["signup"]),
    (err: unknown) => err instanceof FailClosed && err.code === "production_disabled",
  );
});
