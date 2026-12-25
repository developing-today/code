import test from "node:test";
import assert from "node:assert/strict";

import {
  BUILTIN_SYSTEMS,
  checkSpdxPolicy,
  createSystemRegistry,
  defaultRegistry,
  validateSystemDescriptor,
} from "../system-registry.mjs";

function sampleDescriptor(overrides = {}) {
  return {
    ...BUILTIN_SYSTEMS[0],
    limits: { ...BUILTIN_SYSTEMS[0].limits },
    capabilities: { ...BUILTIN_SYSTEMS[0].capabilities },
    license: { ...BUILTIN_SYSTEMS[0].license },
    extensions: [...BUILTIN_SYSTEMS[0].extensions],
    ...overrides,
  };
}

test("defaultRegistry exposes immutable wasm4 pilot descriptor (oracle: Contract #1)", () => {
  const wasm4 = defaultRegistry.get("wasm4");
  assert.ok(wasm4);
  assert.equal(wasm4.kind, "machine-runtime/v1");
  assert.equal(wasm4.systemId, "wasm4");
  assert.equal(wasm4.profileId, "wasm4-v1");
  assert.equal(wasm4.status, "active");
  assert.equal(wasm4.limits.width, 160);
  assert.equal(wasm4.limits.height, 160);
  assert.equal(wasm4.limits.targetHz, 60);
  assert.equal(wasm4.limits.maxRomBytes, 65536);
  assert.equal(wasm4.limits.maxMemoryBytes, 65536);
  assert.equal(wasm4.capabilities.display, "framebuffer");
  assert.equal(wasm4.capabilities.displayFormat, "2bpp-4color");
  assert.deepEqual(wasm4.capabilities.input, ["gamepad-4", "mouse"]);
  assert.equal(wasm4.capabilities.stepMode, "frame");
  assert.equal(wasm4.capabilities.save, true);
  assert.equal(wasm4.capabilities.resetSameRom, true);
  assert.equal(wasm4.cabinetRoute, "/try/system/wasm4/");
  assert.equal(Object.isFrozen(wasm4), true);
  assert.equal(Object.isFrozen(wasm4.limits), true);
  assert.equal(Object.isFrozen(wasm4.capabilities), true);
  assert.equal(Object.isFrozen(wasm4.capabilities.input), true);
  assert.equal(Object.isFrozen(wasm4.license), true);
  assert.throws(() => {
    wasm4.limits.width = 999;
  }, TypeError);
});

test("legacy descriptors normalize to a machine runtime and Roc app platforms require measured majority evidence (oracle: #32083 acceptance)", () => {
  const legacy = validateSystemDescriptor(sampleDescriptor());
  assert.equal(legacy.ok, true);
  assert.equal(legacy.value.kind, "machine-runtime/v1");

  const unmeasured = validateSystemDescriptor(
    sampleDescriptor({ kind: "roc-app-platform/v1" })
  );
  assert.equal(unmeasured.ok, false);
  assert.match(unmeasured.errors.join(" "), /appCompatibility/);

  const fixture = validateSystemDescriptor(
    sampleDescriptor({ kind: "fixture-subset/v1" })
  );
  assert.equal(fixture.ok, true);
  assert.equal(fixture.value.kind, "fixture-subset/v1");

  const unknownKind = validateSystemDescriptor(
    sampleDescriptor({ kind: "roc-platform" })
  );
  assert.equal(unknownKind.ok, false);

  const notMajority = validateSystemDescriptor(
    sampleDescriptor({
      kind: "roc-app-platform/v1",
      appCompatibility: {
        catalog: "ordinary-id-apps/v1",
        eligibleCount: 10,
        runnableCount: 5,
        exclusions: [],
        evidenceRef: "https://example.test/conformance/1",
      },
    })
  );
  assert.equal(notMajority.ok, false);
  assert.match(notMajority.errors.join(" "), /more than half/);

  const platform = validateSystemDescriptor(
    sampleDescriptor({
      kind: "roc-app-platform/v1",
      appCompatibility: {
        catalog: "ordinary-id-apps/v1",
        eligibleCount: 10,
        runnableCount: 7,
        exclusions: [
          { reason: "requires camera capability", count: 2 },
          { reason: "requires network capability", count: 1 },
        ],
        evidenceRef: "https://example.test/conformance/2",
      },
    })
  );
  assert.equal(platform.ok, true);
  assert.equal(platform.value.kind, "roc-app-platform/v1");

  const mismatchedExclusions = validateSystemDescriptor(
    sampleDescriptor({
      kind: "roc-app-platform/v1",
      appCompatibility: {
        catalog: "ordinary-id-apps/v1",
        eligibleCount: 10,
        runnableCount: 7,
        exclusions: [{ reason: "requires camera capability", count: 1 }],
        evidenceRef: "https://example.test/conformance/3",
      },
    })
  );
  assert.equal(mismatchedExclusions.ok, false);
  assert.match(mismatchedExclusions.errors.join(" "), /account for every/);
});

test("validateSystemDescriptor rejects non-kebab ids, bad routes, enums, and limits (oracle: Contract #1)", () => {
  const badId = validateSystemDescriptor(sampleDescriptor({ systemId: "WASM_4" }));
  assert.equal(badId.ok, false);

  const badRoute = validateSystemDescriptor(sampleDescriptor({ cabinetRoute: "/games/wasm4" }));
  assert.equal(badRoute.ok, false);

  const badStatus = validateSystemDescriptor(sampleDescriptor({ status: "shipped" }));
  assert.equal(badStatus.ok, false);

  const badDisplay = validateSystemDescriptor(
    sampleDescriptor({ capabilities: { ...BUILTIN_SYSTEMS[0].capabilities, display: "vector" } })
  );
  assert.equal(badDisplay.ok, false);

  const badInput = validateSystemDescriptor(
    sampleDescriptor({ capabilities: { ...BUILTIN_SYSTEMS[0].capabilities, input: "gamepad" } })
  );
  assert.equal(badInput.ok, false);

  const badStep = validateSystemDescriptor(
    sampleDescriptor({ capabilities: { ...BUILTIN_SYSTEMS[0].capabilities, stepMode: "cycle" } })
  );
  assert.equal(badStep.ok, false);

  const badLimit = validateSystemDescriptor(
    sampleDescriptor({ limits: { ...BUILTIN_SYSTEMS[0].limits, maxRomBytes: 0 } })
  );
  assert.equal(badLimit.ok, false);

  const badUrl = validateSystemDescriptor(
    sampleDescriptor({
      license: { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: "javascript:alert(1)" },
    })
  );
  assert.equal(badUrl.ok, false);
});

test("SPDX policy rejects NC, GPL, LGPL, AGPL, SSPL, BUSL, and compound leaks (oracle: #31678 C3)", () => {
  for (const spdx of [
    "CC-BY-NC-4.0",
    "CC-BY-NC-SA-4.0",
    "CC-BY-NC-4.0 OR MIT",
    "GPL-2.0-only",
    "GPL-3.0-or-later",
    "LGPL-2.1",
    "AGPL-3.0",
    "MIT AND GPL-3.0",
    "SSPL-1.0",
    "BUSL-1.1",
    "Apache-2.0 AND CommonsClause",
    "LicenseRef-Unknown",
  ]) {
    const res = checkSpdxPolicy(spdx);
    assert.equal(res.ok, false, `expected reject for ${spdx}`);
    const descRes = validateSystemDescriptor(
      sampleDescriptor({ license: { ...BUILTIN_SYSTEMS[0].license, spdx } })
    );
    assert.equal(descRes.ok, false, `expected descriptor reject for ${spdx}`);
  }
  assert.equal(checkSpdxPolicy("MIT OR Apache-2.0").ok, true);
});

test("createSystemRegistry rejects duplicates and supports status/extension queries (oracle: registry uniqueness)", () => {
  assert.throws(
    () => createSystemRegistry([BUILTIN_SYSTEMS[0], sampleDescriptor()]),
    /Duplicate systemId/
  );
  const reg = createSystemRegistry(BUILTIN_SYSTEMS);
  assert.equal(reg.listByStatus("active").length, 1);
  assert.equal(reg.listByStatus("blocked-license").length, 0);
  assert.equal(reg.findByExtension(".WASM").length, 1);
  assert.equal(reg.findByExtension(".gb").length, 0);
});
