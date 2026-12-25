import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  resolveSaveLookupIdentity,
  selectChip8CatalogEntry,
  selectStandardCartEntry,
  stripCabinetFraming,
  verifyShaPrefix,
} from "../../system/system.mjs";
import { defaultRegistry } from "../system-registry.mjs";
import { createMemorySaveStore } from "../save-envelope.mjs";
import { createAdapter as createGbAdapter } from "../adapters/gb.mjs";
import { createAdapter as createChip8Adapter } from "../adapters/chip8.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const platformsDir = path.resolve(here, "..");
const systemMjsPath = path.resolve(here, "../../system/system.mjs");

test("system.mjs stripCabinetFraming enforces strict return=super and cabinet=1 allowlist (oracle: C2 #6 untrusted query defense)", () => {
  const valid = stripCabinetFraming("?return=super&cabinet=1&sha256=abcdef123456");
  assert.equal(valid.cleanSearch, "?sha256=abcdef123456");
  assert.equal(valid.framingParams.get("return"), "super");
  assert.equal(valid.framingParams.get("cabinet"), "1");

  const hostile = stripCabinetFraming("?return=javascript:alert(1)&cabinet=evil&sha256=abcdef123456");
  assert.equal(hostile.cleanSearch, "?sha256=abcdef123456");
  assert.equal(hostile.framingParams.has("return"), false);
  assert.equal(hostile.framingParams.has("cabinet"), false);

  const partial = stripCabinetFraming("?return=javascript:alert(1)&cabinet=1");
  assert.equal(partial.cleanSearch, "");
  assert.equal(partial.framingParams.has("return"), false);
  assert.equal(partial.framingParams.get("cabinet"), "1");
});

test("system.mjs verifyShaPrefix fails closed when digest is unavailable or mismatched (oracle: C2 #4 fail-closed sha256 deep-link)", () => {
  const digest = "f5bfd2be3af8" + "0".repeat(52);
  assert.equal(verifyShaPrefix(digest, null).ok, true);
  assert.equal(verifyShaPrefix(digest, "f5bfd2be3af8").ok, true);
  assert.equal(verifyShaPrefix(digest, "F5BFD2BE3AF8").ok, true);
  assert.equal(verifyShaPrefix(digest, "deadbeef").ok, false);
  assert.equal(verifyShaPrefix(null, "deadbeef").ok, false);
  assert.equal(verifyShaPrefix("", "deadbeef").ok, false);
  assert.equal(verifyShaPrefix("78b7f0cf3159d52e", "78b7f0cf").ok, false);
});

test("system.mjs catalog selectors resolve all 40 CHIP-8 carts and fail closed on unknown slugs (oracle: C2 #5 full catalog & unknown-slug fail-closed)", () => {
  const archiveJson = JSON.parse(
    fs.readFileSync(path.join(platformsDir, "notices/chip8-archive.json"), "utf8"),
  );
  assert.equal(archiveJson.cartridges.length, 40);

  // Cart #13 ("chip8/fuse") beyond index 11 must resolve cleanly and appear in displayedCarts.
  const fuseSel = selectChip8CatalogEntry(archiveJson.cartridges, "fuse", 12);
  assert.equal(fuseSel.notFound, false);
  assert.equal(fuseSel.matched?.cartridgeId, "chip8/fuse");
  assert.ok(fuseSel.displayedCarts.some((c) => c.cartridgeId === "chip8/fuse"));

  // Every one of the 40 verified CHIP-8 cartridges resolves by slug and matches its sha256 prefix.
  for (const cart of archiveJson.cartridges) {
    const slug = cart.cartridgeId.split("/")[1];
    const sel = selectChip8CatalogEntry(archiveJson.cartridges, slug, 12);
    assert.equal(sel.notFound, false, `expected ${cart.cartridgeId} to resolve`);
    assert.equal(sel.matched?.cartridgeId, cart.cartridgeId);
    assert.equal(verifyShaPrefix(sel.matched.sha256, cart.sha256.slice(0, 12)).ok, true);
  }

  // Unknown CHIP-8 slug must fail closed (notFound=true, matched=null, never silently pick index 0).
  const missingChip8 = selectChip8CatalogEntry(archiveJson.cartridges, "nonexistent", 12);
  assert.equal(missingChip8.notFound, true);
  assert.equal(missingChip8.matched, null);

  // Unknown standard console slug must fail closed (notFound=true, matched=null).
  const stdEntries = [{ slug: "beacon", cartridgeId: "wasm4/beacon" }];
  assert.equal(selectStandardCartEntry(stdEntries, "beacon").matched?.slug, "beacon");
  const missingStd = selectStandardCartEntry(stdEntries, "nonexistent");
  assert.equal(missingStd.notFound, true);
  assert.equal(missingStd.matched, null);
});

test("system.mjs resolveSaveLookupIdentity matches saveStore keys for GB/GBC (16-char guestHash) and Super-CHIP/XO-CHIP (chip8 systemId) (oracle: R1/C2 save-restore key parity)", () => {
  const store = createMemorySaveStore();
  const gbCoreBytes = new Uint8Array(
    fs.readFileSync(path.join(platformsDir, "fixtures/gb/core/gb_core.wasm")),
  );

  for (const [sysId, fixtureFile] of [
    ["gb", "fixtures/gb/homebrew.gb"],
    ["gbc", "fixtures/gb/homebrew.gbc"],
  ]) {
    const sys = defaultRegistry.get(sysId);
    const romBytes = new Uint8Array(fs.readFileSync(path.join(platformsDir, fixtureFile)));
    const adapter = createGbAdapter({ systemId: sysId, coreWasm: gbCoreBytes });
    const val = adapter.validate(romBytes, { profileId: sys.profileId });
    assert.equal(val.ok, true);
    const loadRes = adapter.load(romBytes, { cartId: `${sysId}/homebrew`, profileId: sys.profileId });
    assert.equal(loadRes.ok, true);
    adapter.runFrame();
    const snap = adapter.snapshot();
    assert.equal(snap.ok, true);
    const put = store.put(snap.envelope);
    assert.equal(put.ok, true);

    // gb.mjs getDiagnostics().guestHash is 16 chars; resolveSaveLookupIdentity must ignore it
    // and select the full 64-hex digest from activeCartDigest/entry so saveStore.get succeeds.
    assert.equal(adapter.getDiagnostics().guestHash.length, 16);
    const lookup = resolveSaveLookupIdentity({
      adapter,
      activeSystem: sys,
      activeCartDigest: val.digest,
      activeCartEntry: { sha256: null },
    });
    assert.equal(lookup.systemId, sysId);
    assert.equal(lookup.profileId, sys.profileId);
    assert.equal(lookup.sha256, snap.envelope.sha256);
    const stored = store.get(lookup.systemId, lookup.profileId, lookup.sha256);
    assert.ok(stored, `expected stored save for ${sysId}`);
    assert.equal(adapter.restore(stored).ok, true);
  }

  // Super-CHIP & XO-CHIP: chip8.mjs snapshots under systemId="chip8" and profileId="superchip"|"xochip".
  const fakeSha = "c".repeat(64);
  for (const profileId of ["superchip", "xochip"]) {
    const sys = defaultRegistry.get(profileId);
    const adapter = createChip8Adapter({ profileId, host: null, executionTier: "degraded-preview" });
    const lookup = resolveSaveLookupIdentity({
      adapter,
      activeSystem: sys,
      activeCartDigest: fakeSha,
      activeCartEntry: { sha256: fakeSha },
    });
    assert.equal(lookup.systemId, "chip8", `expected chip8 save systemId for ${profileId}`);
    assert.equal(lookup.profileId, profileId);
    assert.equal(lookup.sha256, fakeSha);
  }

  // Malformed/truncated digest alone must resolve to null (never throw uncaught buildSaveKey error).
  const badLookup = resolveSaveLookupIdentity({
    adapter: {
      describe: () => ({ systemId: "gb", profileId: "dmg-homebrew" }),
      getDiagnostics: () => ({ guestHash: "78b7f0cf3159d52e" }),
    },
    activeSystem: defaultRegistry.get("gb"),
    activeCartDigest: null,
    activeCartEntry: { sha256: null },
  });
  assert.equal(badLookup.sha256, null);
});

test("system.mjs passes numeric i32 participant (1, not 1n BigInt) to Roc WebWasmApp.update (oracle: C2 #1 live WASM dispatch contract)", () => {
  const src = fs.readFileSync(systemMjsPath, "utf8");
  assert.match(src, /app\.update\(\s*1\s*,\s*cmd\s*\)/);
  assert.doesNotMatch(src, /app\.update\(\s*1n\s*,/);
});
