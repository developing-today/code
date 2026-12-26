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

test("validateCartridgeManifest defeats required-field TOCTOU flips, revoked Proxies, throwing getters, Symbol keys, non-plain objects, unsafe ints, and id-roc-platform systemDescriptor (oracle: #32083 R2 Contract #2 hardening)", () => {
  const wasm4 = defaultRegistry.get("wasm4");
  const base = fixtures[0];

  // JSON Schema whitespace-only parity for compatibilityScope.
  assert.equal(schema.properties.compatibilityScope.pattern, "\\S");
  assert.equal(new RegExp(schema.properties.compatibilityScope.pattern).test("   "), false);
  assert.equal(new RegExp(schema.properties.compatibilityScope.pattern).test("ok"), true);

  // 1. Single-read TOCTOU immunity across spdx, upstreamUrl, deepLink, sizeBytes, keyMap, quirks.
  let spdxReads = 0;
  const spdxFlip = {
    ...base,
    get spdx() {
      spdxReads += 1;
      return spdxReads === 1 ? "MIT" : "GPL-3.0-only";
    },
  };
  const spdxRes = validateCartridgeManifest(spdxFlip, wasm4);
  assert.equal(spdxRes.ok, true);
  assert.equal(spdxReads, 1);
  assert.equal(spdxRes.value.spdx, "MIT");

  let urlReads = 0;
  const urlFlip = {
    ...base,
    get upstreamUrl() {
      urlReads += 1;
      return urlReads === 1 ? base.upstreamUrl : "javascript:alert(1)";
    },
  };
  const urlRes = validateCartridgeManifest(urlFlip, wasm4);
  assert.equal(urlRes.ok, true);
  assert.equal(urlReads, 1);
  assert.equal(urlRes.value.upstreamUrl, base.upstreamUrl);

  let linkReads = 0;
  const linkFlip = {
    ...base,
    get deepLink() {
      linkReads += 1;
      return linkReads === 1 ? base.deepLink : "javascript:alert(1)";
    },
  };
  const linkRes = validateCartridgeManifest(linkFlip, wasm4);
  assert.equal(linkRes.ok, true);
  assert.equal(linkReads, 1);
  assert.equal(linkRes.value.deepLink, base.deepLink);

  let sizeReads = 0;
  const sizeFlip = {
    ...base,
    get sizeBytes() {
      sizeReads += 1;
      return sizeReads === 1 ? 1024 : 999_999_999;
    },
  };
  const sizeRes = validateCartridgeManifest(sizeFlip, wasm4);
  assert.equal(sizeRes.ok, true);
  assert.equal(sizeReads, 1);
  assert.equal(sizeRes.value.sizeBytes, 1024);

  let keyMapReads = 0;
  const keyMapFlip = {
    ...base,
    get keyMap() {
      keyMapReads += 1;
      return keyMapReads === 1 ? { ArrowUp: "Up" } : { ArrowUp: 1337, evil: { nested: true } };
    },
  };
  const keyMapRes = validateCartridgeManifest(keyMapFlip, wasm4);
  assert.equal(keyMapRes.ok, true);
  assert.equal(keyMapReads, 1);
  assert.deepEqual(keyMapRes.value.keyMap, { ArrowUp: "Up" });

  let quirksReads = 0;
  const circular = {};
  circular.self = circular;
  const quirksFlip = {
    ...base,
    get quirks() {
      quirksReads += 1;
      return quirksReads === 1 ? { ok: true } : circular;
    },
  };
  const quirksRes = validateCartridgeManifest(quirksFlip, wasm4);
  assert.equal(quirksRes.ok, true);
  assert.equal(quirksReads, 1);
  assert.deepEqual(quirksRes.value.quirks, { ok: true });

  // 2. Revoked Proxy (root, quirks, systemDescriptor) and throwing getters fail closed (never throw).
  const { proxy: revokedRoot, revoke: revokeRoot } = Proxy.revocable(base, {});
  revokeRoot();
  assert.equal(validateCartridgeManifest(revokedRoot, wasm4).ok, false);

  const { proxy: revokedQuirks, revoke: revokeQuirks } = Proxy.revocable({}, {});
  revokeQuirks();
  assert.equal(validateCartridgeManifest({ ...base, quirks: revokedQuirks }, wasm4).ok, false);

  const { proxy: revokedSys, revoke: revokeSys } = Proxy.revocable(wasm4, {});
  revokeSys();
  assert.equal(validateCartridgeManifest(base, revokedSys).ok, false);

  const throwingSpdx = {
    ...base,
    get spdx() {
      throw new Error("getter bomb");
    },
  };
  assert.equal(validateCartridgeManifest(throwingSpdx, wasm4).ok, false);

  // 3. Symbol keys, Date / RegExp / class instances, and unsafe integer sizeBytes fail closed.
  const withSym = { ...base, [Symbol("hidden")]: 1 };
  assert.equal(validateCartridgeManifest(withSym, wasm4).ok, false);
  assert.equal(
    validateCartridgeManifest({ ...base, quirks: { [Symbol("q")]: 1 } }, wasm4).ok,
    false
  );
  assert.equal(validateCartridgeManifest(new Date(), wasm4).ok, false);
  assert.equal(validateCartridgeManifest({ ...base, quirks: new Date() }, wasm4).ok, false);
  class CustomBox {
    constructor() {
      this.note = "x";
    }
  }
  assert.equal(validateCartridgeManifest({ ...base, quirks: new CustomBox() }, wasm4).ok, false);
  assert.equal(validateCartridgeManifest({ ...base, sizeBytes: 1e21 }, null).ok, false);

  // 4. Targeting an id-roc-platform systemDescriptor fails closed even when manifest omits optional fields.
  const rocPlatformSys = {
    ...wasm4,
    runtimeKind: "id-roc-platform",
    rocAppPlatform: true,
    compatibility: { ...wasm4.compatibility, tier: "id-roc-catalog" },
  };
  const targetRes = validateCartridgeManifest(base, rocPlatformSys);
  assert.equal(targetRes.ok, false);
  assert.ok(targetRes.errors.some((e) => e.includes("id-roc-platform")));
});

test("createCartridgeCatalog enforces single-read TOCTOU on systemId and safely rejects revoked Proxy, Symbol, Object.create(null), and hostile registry/entries (oracle: Contract #2 catalog TOCTOU & safe formatting)", () => {
  const base = fixtures[0];

  // 1. Single-read TOCTOU on raw.systemId inside createCartridgeCatalog.
  let sysReads = 0;
  const toctouEntry = {
    ...base,
    get systemId() {
      sysReads += 1;
      return sysReads === 1 ? "wasm4" : "evil-system";
    },
  };
  const catalog = createCartridgeCatalog([toctouEntry], defaultRegistry);
  assert.equal(sysReads, 1, "createCartridgeCatalog must read raw.systemId strictly once");
  assert.equal(catalog.list().length, 1);
  assert.equal(catalog.list()[0].systemId, "wasm4");

  // 2. Revoked Proxy entry must throw domain Error (not raw Proxy revoked TypeError) with or without registry.
  const { proxy: revokedEntry, revoke: revokeEntry } = Proxy.revocable(base, {});
  revokeEntry();
  for (const reg of [null, defaultRegistry]) {
    let err = null;
    try {
      createCartridgeCatalog([revokedEntry], reg);
    } catch (e) {
      err = e;
    }
    assert.ok(err instanceof Error);
    assert.notEqual(err.name, "TypeError", `revoked entry must not leak raw TypeError: ${err.message}`);
    assert.match(err.message, /Invalid cartridge manifest/);
  }

  // 3. Symbol and Object.create(null) systemId / cartridgeId must not crash with raw TypeError coercion.
  for (const hostile of [
    { ...base, systemId: Symbol("sys") },
    { ...base, systemId: Object.create(null) },
    { ...base, cartridgeId: Symbol("cart") },
    { ...base, cartridgeId: Object.create(null) },
    { ...base, systemId: { toString: null, valueOf: null } },
  ]) {
    for (const reg of [null, defaultRegistry]) {
      let err = null;
      try {
        createCartridgeCatalog([hostile], reg);
      } catch (e) {
        err = e;
      }
      assert.ok(err instanceof Error);
      assert.notEqual(err.name, "TypeError", `hostile entry must not leak raw TypeError: ${err.message}`);
    }
  }

  // 4. Hostile entries container and hostile registry fail cleanly.
  const { proxy: revokedEntries, revoke: revokeEntries } = Proxy.revocable([], {});
  revokeEntries();
  assert.throws(() => createCartridgeCatalog(revokedEntries, defaultRegistry), TypeError);
  assert.throws(() => createCartridgeCatalog("not-array", defaultRegistry), TypeError);

  const { proxy: revokedReg, revoke: revokeReg } = Proxy.revocable(defaultRegistry, {});
  revokeReg();
  assert.throws(() => createCartridgeCatalog([base], revokedReg), TypeError);
  assert.throws(() => createCartridgeCatalog([base], {}), TypeError);
  assert.throws(
    () =>
      createCartridgeCatalog([base], {
        get() {
          throw new Error("registry boom");
        },
      }),
    /Failed looking up systemId in registry/,
  );

  // 5. CH-1: pure JSON { toString: null, valueOf: null } on profileId/systemId and hostile systemDescriptor never throw raw TypeError.
  const pureJsonBadProfile = JSON.parse(
    JSON.stringify({ ...base, profileId: { toString: null, valueOf: null } }),
  );
  const pureJsonBadSystem = JSON.parse(
    JSON.stringify({ ...base, systemId: { toString: null, valueOf: null } }),
  );
  const wasm4 = defaultRegistry.get("wasm4");
  const badProfRes = validateCartridgeManifest(pureJsonBadProfile, wasm4);
  assert.equal(badProfRes.ok, false);
  assert.ok(badProfRes.errors.some((e) => e.includes("profileId")));
  const badSysRes = validateCartridgeManifest(pureJsonBadSystem, wasm4);
  assert.equal(badSysRes.ok, false);
  assert.ok(badSysRes.errors.some((e) => e.includes("systemId")));

  let catProfErr = null;
  try {
    createCartridgeCatalog([pureJsonBadProfile], defaultRegistry);
  } catch (e) {
    catProfErr = e;
  }
  assert.ok(catProfErr instanceof Error);
  assert.notEqual(catProfErr.name, "TypeError", `pure JSON profileId must not leak TypeError: ${catProfErr.message}`);
  assert.match(catProfErr.message, /Invalid cartridge manifest/);

  const { proxy: revVal, revoke: revokeVal } = Proxy.revocable({}, {});
  revokeVal();
  const throwingToString = {
    toString() {
      throw new Error("toString_bomb");
    },
  };
  for (const hostileSys of [
    { systemId: Symbol("x"), profileId: "wasm4-v1" },
    { systemId: "wasm4", profileId: Object.create(null) },
    { systemId: "wasm4", profileId: revVal },
    { systemId: throwingToString, profileId: "wasm4-v1" },
    { systemId: "wasm4", profileId: throwingToString },
  ]) {
    const res = validateCartridgeManifest(base, hostileSys);
    assert.equal(res.ok, false);
    assert.ok(res.errors.length >= 1);

    let regErr = null;
    try {
      createCartridgeCatalog([base], { get: () => hostileSys });
    } catch (e) {
      regErr = e;
    }
    assert.ok(regErr instanceof Error);
    assert.notEqual(regErr.name, "TypeError", `hostile systemDescriptor must not leak TypeError: ${regErr.message}`);
    assert.match(regErr.message, /Invalid cartridge manifest/);
  }

  // 6. CH-3: Proxy entries with hostile .length (NaN, -1, Symbol, throwing valueOf) fail closed with TypeError.
  for (const badLen of [
    Number.NaN,
    -1,
    Number.POSITIVE_INFINITY,
    Number.MAX_SAFE_INTEGER + 1,
    Symbol("len"),
    {
      valueOf() {
        throw new Error("valof_boom");
      },
    },
  ]) {
    const hostileEntries = new Proxy([base], {
      get(target, prop, receiver) {
        if (prop === "length") return badLen;
        return Reflect.get(target, prop, receiver);
      },
    });
    assert.throws(
      () => createCartridgeCatalog(hostileEntries, defaultRegistry),
      (err) =>
        err instanceof TypeError &&
        err.message === "createCartridgeCatalog expects an array of manifest entries",
      `hostile entries.length (${typeof badLen === "symbol" ? "symbol" : String(badLen)}) must throw domain TypeError`,
    );
  }
});
