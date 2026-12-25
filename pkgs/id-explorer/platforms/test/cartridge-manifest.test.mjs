import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  CARTRIDGE_MANIFEST_SCHEMA,
  createCartridgeCatalog,
  validateCartridgeManifest,
} from "../cartridge-manifest.mjs";
import { defaultRegistry } from "../system-registry.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const manifestPath = path.resolve(here, "../fixtures/wasm4/manifest.json");
const schemaPath = path.resolve(here, "../cartridge-manifest.schema.json");
const fixtures = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
const schema = JSON.parse(fs.readFileSync(schemaPath, "utf8"));

test("fixture manifest matches JSON Schema required keys and validates against wasm4 descriptor (oracle: Contract #2)", () => {
  assert.equal(schema.properties.schema.const, CARTRIDGE_MANIFEST_SCHEMA);
  const requiredSet = new Set(schema.required);
  const wasm4 = defaultRegistry.get("wasm4");

  for (const entry of fixtures) {
    assert.deepEqual(new Set(Object.keys(entry)), requiredSet);
    const res = validateCartridgeManifest(entry, wasm4);
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(Object.isFrozen(res.value), true);
  }
});

test("validateCartridgeManifest rejects bad sha256, oversized ROM, NC/GPL SPDX, and mismatched deepLink (oracle: Contract #2)", () => {
  const wasm4 = defaultRegistry.get("wasm4");
  const base = fixtures[0];

  assert.equal(validateCartridgeManifest({ ...base, sha256: "ABCD" }, wasm4).ok, false);
  assert.equal(
    validateCartridgeManifest({ ...base, sizeBytes: wasm4.limits.maxRomBytes + 1 }, wasm4).ok,
    false
  );
  assert.equal(validateCartridgeManifest({ ...base, spdx: "CC-BY-NC-4.0" }, wasm4).ok, false);
  assert.equal(validateCartridgeManifest({ ...base, spdx: "GPL-3.0-only" }, wasm4).ok, false);
  assert.equal(
    validateCartridgeManifest(
      { ...base, deepLink: "/try/system/wasm4/cart/beacon/?sha256=deadbeefdead" },
      wasm4
    ).ok,
    false
  );
  assert.equal(
    validateCartridgeManifest({ ...base, extraField: true }, wasm4).ok,
    false
  );
});

test("createCartridgeCatalog supports lookup, system filtering, search, and rejects duplicates (oracle: catalog API)", () => {
  const catalog = createCartridgeCatalog(fixtures, defaultRegistry);
  assert.equal(catalog.list().length, 2);
  assert.equal(catalog.get("wasm4/beacon")?.title, "Beacon");
  assert.equal(catalog.findBySystem("wasm4", "wasm4-v1").length, 2);
  assert.equal(catalog.findBySystem("wasm4", "other-profile").length, 0);
  assert.equal(catalog.search({ query: "diskr" }).length, 1);
  assert.equal(catalog.search({ query: "diskr" })[0].cartridgeId, "wasm4/counter-save");

  assert.throws(
    () => createCartridgeCatalog([fixtures[0], fixtures[0]], defaultRegistry),
    /Duplicate cartridgeId/
  );
});

test("validateCartridgeManifest rejects non-object quirks, dangerous keys, non-http(s) URLs, and invalid calendar dates (oracle: Contract #2 security hardening)", () => {
  const wasm4 = defaultRegistry.get("wasm4");
  const base = fixtures[0];

  assert.equal(validateCartridgeManifest({ ...base, quirks: [] }, wasm4).ok, false);
  const protoKeyMap = JSON.parse(`{"__proto__":{"polluted":"yes"},"ArrowUp":"Up"}`);
  assert.equal(validateCartridgeManifest({ ...base, keyMap: protoKeyMap }, wasm4).ok, false);
  const protoQuirks = JSON.parse(`{"__proto__":{"polluted":"yes"}}`);
  assert.equal(validateCartridgeManifest({ ...base, quirks: protoQuirks }, wasm4).ok, false);
  assert.equal(
    validateCartridgeManifest({ ...base, upstreamUrl: "javascript:alert(1)" }, wasm4).ok,
    false
  );
  assert.equal(
    validateCartridgeManifest({ ...base, upstreamUrl: "ftp://example.org/rom" }, wasm4).ok,
    false
  );
  assert.equal(
    validateCartridgeManifest({ ...base, releaseDate: "9999-99-99" }, wasm4).ok,
    false
  );
  assert.equal(
    validateCartridgeManifest({ ...base, releaseDate: "2026-02-30" }, wasm4).ok,
    false
  );

  const nestedProtoQuirks = JSON.parse(`{"nested":{"__proto__":{"polluted":"yes"}}}`);
  const nestedRes = validateCartridgeManifest({ ...base, quirks: nestedProtoQuirks }, wasm4);
  assert.equal(nestedRes.ok, false);
  assert.ok(nestedRes.errors.some((e) => e.includes("__proto__")));

  const circularQuirks = { note: "loop" };
  circularQuirks.self = circularQuirks;
  const circRes = validateCartridgeManifest({ ...base, quirks: circularQuirks }, wasm4);
  assert.equal(circRes.ok, false);
  assert.ok(circRes.errors.some((e) => e.includes("circular reference")));
});

test("validateCartridgeManifest supports optional #32083 classification fields while failing closed on Roc platform claims and TOCTOU getters (oracle: #32083 Contract #2)", () => {
  const wasm4 = defaultRegistry.get("wasm4");
  const base = fixtures[0];

  // Backward compatibility: omitting optional fields yields exact 17 required keys.
  const legacyRes = validateCartridgeManifest(base, wasm4);
  assert.equal(legacyRes.ok, true);
  assert.equal(Object.hasOwn(legacyRes.value, "runtimeKind"), false);
  assert.equal(Object.hasOwn(legacyRes.value, "rocAppPlatform"), false);

  // Valid optional fields pass and align with systemDescriptor.
  const withOpt = validateCartridgeManifest(
    {
      ...base,
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      compatibilityScope: "Runs on WASM-4 clean-room cart ABI only.",
    },
    wasm4
  );
  assert.equal(withOpt.ok, true, JSON.stringify(withOpt));
  assert.equal(withOpt.value.runtimeKind, "cartridge-machine");
  assert.equal(withOpt.value.rocAppPlatform, false);

  // Rejects id-roc-platform, rocAppPlatform !== false, mismatched system runtimeKind, empty/overlong scope.
  assert.equal(
    validateCartridgeManifest({ ...base, runtimeKind: "id-roc-platform" }, wasm4).ok,
    false
  );
  assert.equal(
    validateCartridgeManifest({ ...base, runtimeKind: "fixture-subset" }, wasm4).ok,
    false
  );
  assert.equal(
    validateCartridgeManifest({ ...base, runtimeKind: "fixture-subset" }, null).ok,
    true
  );
  assert.equal(validateCartridgeManifest({ ...base, rocAppPlatform: true }, wasm4).ok, false);
  assert.equal(validateCartridgeManifest({ ...base, rocAppPlatform: "false" }, wasm4).ok, false);
  assert.equal(validateCartridgeManifest({ ...base, compatibilityScope: "   " }, wasm4).ok, false);
  assert.equal(
    validateCartridgeManifest({ ...base, compatibilityScope: "a".repeat(513) }, wasm4).ok,
    false
  );

  // TOCTOU single-read immunity on optional getter.
  let reads = 0;
  const toctouEntry = {
    ...base,
    get runtimeKind() {
      reads += 1;
      return reads === 1 ? "cartridge-machine" : "id-roc-platform";
    },
  };
  const toctouRes = validateCartridgeManifest(toctouEntry, wasm4);
  assert.equal(toctouRes.ok, true);
  assert.equal(reads, 1, "optional runtimeKind getter must be read strictly once");
  assert.equal(toctouRes.value.runtimeKind, "cartridge-machine");
});
