import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  chip8FrameBudget,
  filterUnifiedCatalog,
  matchesChip8Profile,
  runFrameWithBreakpoints,
  tickChip8Once,
  decodeScreenJsonToRgba,
  formatRuntimeClassification,
  resolveChip8RomUrl,
  resolveSaveLookupIdentity,
  selectChip8CatalogEntry,
  selectStandardCartEntry,
  stripCabinetFraming,
  verifyPinnedEntrySha256,
  verifyShaPrefix,
} from "../../system/system.mjs";
import { buildChip8DeepLink } from "../chip8-console.mjs";
import { defaultRegistry } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";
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

test("system.mjs catalog selectors resolve all 76 CHIP-8 carts and fail closed on unknown slugs (oracle: C2 #5 full catalog & unknown-slug fail-closed)", () => {
  const archiveJson = JSON.parse(
    fs.readFileSync(path.join(platformsDir, "notices/chip8-archive.json"), "utf8"),
  );
  assert.equal(archiveJson.cartridges.length, 76);

  // Cart #13 ("chip8/fuse") beyond index 11 must resolve cleanly and appear in displayedCarts.
  const fuseSel = selectChip8CatalogEntry(archiveJson.cartridges, "fuse", 12);
  assert.equal(fuseSel.notFound, false);
  assert.equal(fuseSel.matched?.cartridgeId, "chip8/fuse");
  assert.ok(fuseSel.displayedCarts.some((c) => c.cartridgeId === "chip8/fuse"));

  // Every one of the 76 verified CHIP-8 cartridges resolves by slug and matches its sha256 prefix.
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

test("system/index.html uses same-origin favicon (zero data: URI CSP violations under starter.ts img-src 'self') (oracle: R3 C2 #1 CSP compliance)", () => {
  const html = fs.readFileSync(path.resolve(here, "../../system/index.html"), "utf8");
  assert.match(html, /<link\s+rel="icon"\s+type="image\/svg\+xml"\s+href="\/try\/store\/icon\.svg"\s*\/>/);
  assert.doesNotMatch(html, /href="data:/i);
  assert.equal(fs.existsSync(path.resolve(here, "../../store/icon.svg")), true);
});

test("CHIP-8 staged fixtures manifest, 3 smoke ROMs, and 76 archive ROMs match exact SHA-256 digests and resolveChip8RomUrl paths (oracle: R3 C2 #2 live CHIP-8 staging)", () => {
  const chip8FixturesDir = path.join(platformsDir, "fixtures/chip8");
  const smokeManifest = JSON.parse(fs.readFileSync(path.join(chip8FixturesDir, "manifest.json"), "utf8"));
  assert.equal(Array.isArray(smokeManifest), true);
  assert.equal(smokeManifest.length, 3);

  for (const entry of smokeManifest) {
    const sys = defaultRegistry.get(entry.systemId);
    assert.ok(sys, `missing registry entry for ${entry.systemId}`);
    const val = validateCartridgeManifest(entry, sys);
    assert.equal(val.ok, true, `manifest invalid for ${entry.cartridgeId}: ${val.errors?.join("; ")}`);
    const romUrl = resolveChip8RomUrl(entry);
    assert.ok(romUrl && romUrl.startsWith("/try/platforms/fixtures/chip8/"));
    const diskPath = path.join(chip8FixturesDir, romUrl.replace(/^\/try\/platforms\/fixtures\/chip8\//, ""));
    const bytes = new Uint8Array(fs.readFileSync(diskPath));
    assert.equal(bytes.byteLength, entry.sizeBytes);
    assert.equal(sha256Hex(bytes), entry.sha256);
  }

  const archiveJson = JSON.parse(
    fs.readFileSync(path.join(platformsDir, "notices/chip8-archive.json"), "utf8"),
  );
  assert.equal(archiveJson.cartridges.length, 76);
  for (const cart of archiveJson.cartridges) {
    const romUrl = resolveChip8RomUrl(cart);
    assert.ok(romUrl && romUrl.startsWith("/try/platforms/fixtures/chip8/roms/"), `bad URL for ${cart.cartridgeId}`);
    const diskPath = path.join(chip8FixturesDir, romUrl.replace(/^\/try\/platforms\/fixtures\/chip8\//, ""));
    const bytes = new Uint8Array(fs.readFileSync(diskPath));
    assert.equal(bytes.byteLength, cart.sizeBytes, `size mismatch for ${cart.cartridgeId}`);
    assert.equal(sha256Hex(bytes), cart.sha256, `sha256 mismatch for ${cart.cartridgeId}`);
  }
});

test("decodeScreenJsonToRgba renders CHIP-8 1bpp and XO-CHIP 2bpp dual-plane frames and system.mjs routes Super-CHIP/XO-CHIP carts on active systemId (oracle: R3 C2 #2/#3 rendering & profile routing)", () => {
  const decoded = decodeScreenJsonToRgba({
    format: "screen-json-v1",
    width: 4,
    height: 1,
    view: JSON.stringify({ width: 4, height: 1, rows: [" #+@"] }),
  });
  assert.ok(decoded);
  assert.equal(decoded.width, 4);
  assert.equal(decoded.height, 1);
  assert.equal(decoded.rgba.length, 16);
  // ' ' -> dark (#0b1118), '#' -> green, '+' -> yellow, '@' -> white
  assert.deepEqual(Array.from(decoded.rgba.slice(0, 4)), [11, 17, 24, 255]);
  assert.deepEqual(Array.from(decoded.rgba.slice(4, 8)), [0, 255, 136, 255]);
  assert.deepEqual(Array.from(decoded.rgba.slice(8, 12)), [255, 226, 56, 255]);
  assert.deepEqual(Array.from(decoded.rgba.slice(12, 16)), [248, 250, 252, 255]);
  assert.equal(decodeScreenJsonToRgba({ format: "screen-json-v1", view: "{bad json" }), null);

  const src = fs.readFileSync(systemMjsPath, "utf8");
  // Oracle: selecting a pinned cart preserves the owning cabinet and all
  // digest bytes. No CHIP-8 alias may silently collapse to the base route.
  const smoke = JSON.parse(fs.readFileSync(path.join(platformsDir, "fixtures/chip8/manifest.json"), "utf8"));
  const archive = JSON.parse(fs.readFileSync(path.join(platformsDir, "notices/chip8-archive.json"), "utf8"));
  const cabinets = ["chip8", "superchip", "xochip"];
  for (const entry of [...smoke, ...archive.cartridges]) {
    const [system, slug] = entry.cartridgeId.split("/");
    assert.deepEqual(cabinets.filter(id => matchesChip8Profile(entry, id)), [system]);
    assert.equal(buildChip8DeepLink(entry, 64), `/try/system/${system}/cart/${slug}/?sha256=${entry.sha256}`);
  }
  assert.match(src, /appendFraming\(buildChip8DeepLink\(entry, 64\), framingParams\)/);
  assert.match(src, /const resumeRes = activeAdapter\.resume\(\)/);
});

test("system.mjs verifyPinnedEntrySha256 rejects tampered ROMs before adapter.load() on default boot, slug deep-link, and SPA click paths (oracle: R4 C2 F1 pinned sha256 fail-closed)", () => {
  const realSha = "96c546d1ecc50776a5634562392eb94fec3f1cad888a124103b54fc3f83d44dc";
  const tamperedSha = "add742f92662743f1db5555317c6bd6f46fcc5a132056c504b9b111ddf99a031";
  const entry = { cartridgeId: "chip8/base-smoke", slug: "base-smoke", sha256: realSha };

  // Matching pinned sha256 passes on default boot (expectedShaPrefix=null), prefix, and full click sha256.
  assert.equal(verifyPinnedEntrySha256(entry, realSha, null).ok, true);
  assert.equal(verifyPinnedEntrySha256(entry, realSha, realSha.slice(0, 12)).ok, true);
  assert.equal(verifyPinnedEntrySha256(entry, realSha, realSha).ok, true);

  // Tampered bytes MUST fail closed even when expectedShaPrefix is null (default boot / slug-only deep link).
  const defaultBootTamper = verifyPinnedEntrySha256(entry, tamperedSha, null);
  assert.equal(defaultBootTamper.ok, false);
  assert.match(defaultBootTamper.reason, /pinned sha256 mismatch/);

  // Tampered bytes on SPA Load/Deep Link click (expectedShaPrefix === entry.sha256) MUST fail closed.
  const spaClickTamper = verifyPinnedEntrySha256(entry, tamperedSha, entry.sha256);
  assert.equal(spaClickTamper.ok, false);
  assert.match(spaClickTamper.reason, /pinned sha256 mismatch/);

  // Deep-link prefix mismatch still reports deep-link mismatch and fails closed.
  const deepLinkMismatch = verifyPinnedEntrySha256(entry, realSha, "deadbeef1234");
  assert.equal(deepLinkMismatch.ok, false);
  assert.match(deepLinkMismatch.reason, /deep-link sha256/);

  // Missing or malformed validated digest or malformed pinned sha256 MUST fail closed.
  assert.equal(verifyPinnedEntrySha256(entry, null, null).ok, false);
  assert.equal(verifyPinnedEntrySha256(entry, "78b7f0cf3159d52e", null).ok, false);
  assert.equal(
    verifyPinnedEntrySha256({ cartridgeId: "chip8/bad", sha256: "not-a-sha" }, realSha, null).ok,
    false,
  );

  // Verify system.mjs gates BOTH loadChip8Cart and loadCart with verifyPinnedEntrySha256 before adapter.load()
  // and passes entry?.sha256 || null from renderCartridgeList callbacks (never null).
  const src = fs.readFileSync(systemMjsPath, "utf8");
  const pinCalls = src.match(/verifyPinnedEntrySha256\(entry,\s*validatedDigest,\s*expectedShaPrefix\)/g) || [];
  assert.equal(pinCalls.length, 2, "expected verifyPinnedEntrySha256 in both loadChip8Cart and loadCart");
  assert.match(src, /loadChip8Cart\(entry,\s*entry\?\.sha256 \|\| null\)/);
  assert.match(src, /loadCart\(entry,\s*entry\?\.sha256 \|\| null\)/);
  assert.doesNotMatch(src, /loadChip8Cart\(entry,\s*null\)/);
  assert.doesNotMatch(src, /loadCart\(entry,\s*null\)/);
  assert.match(src, /res\.halted === true \|\| res\.records\?\.halted === true/);
});

test("system.mjs verifyPinnedEntrySha256 and verifyShaPrefix fail closed on empty/missing pins, TOCTOU getters, revoked Proxy, and Symbol prefixes (oracle: R5 F1-R5 & C1 Finding 3)", () => {
  const realSha = "96c546d1ecc50776a5634562392eb94fec3f1cad888a124103b54fc3f83d44dc";
  const badSha = "add742f92662743f1db5555317c6bd6f46fcc5a132056c504b9b111ddf99a031";

  // F1-R5: Empty "", null, or omitted entry.sha256 MUST fail closed unconditionally.
  for (const [label, entry] of [
    ["empty_string", { cartridgeId: "wasm4/beacon", sha256: "" }],
    ["null_sha", { cartridgeId: "wasm4/beacon", sha256: null }],
    ["omitted_sha", { cartridgeId: "wasm4/beacon" }],
    ["empty_sha_null_digest", { cartridgeId: "wasm4/beacon", sha256: "" }],
  ]) {
    const digest = label === "empty_sha_null_digest" ? null : realSha;
    const res = verifyPinnedEntrySha256(entry, digest, null);
    assert.equal(res.ok, false, `${label}: expected fail-closed`);
    assert.match(res.reason, /missing or invalid pinned sha256 metadata/, label);
  }

  // Missing/null/malformed entry MUST fail closed without throwing.
  for (const badEntry of [null, undefined, "str", 42, Symbol("entry")]) {
    const res = verifyPinnedEntrySha256(badEntry, realSha, null);
    assert.equal(res.ok, false);
    assert.match(res.reason, /invalid cartridge metadata/);
  }

  // Revoked Proxy entry MUST fail closed without throwing TypeError.
  const { proxy: revokedEntry, revoke } = Proxy.revocable(
    { cartridgeId: "chip8/base-smoke", sha256: realSha },
    {},
  );
  revoke();
  const revokedRes = verifyPinnedEntrySha256(revokedEntry, realSha, null);
  assert.equal(revokedRes.ok, false);
  assert.match(revokedRes.reason, /invalid cartridge metadata/);

  // Throwing sha256 getter MUST fail closed without throwing.
  const throwingEntry = {
    cartridgeId: "chip8/throw",
    get sha256() {
      throw new Error("boom");
    },
  };
  const throwRes = verifyPinnedEntrySha256(throwingEntry, realSha, null);
  assert.equal(throwRes.ok, false);
  assert.match(throwRes.reason, /invalid cartridge metadata/);

  // TOCTOU getter trap: entry.sha256 MUST be read exactly once, defeating flipping getters.
  let reads = 0;
  const flippingToBad = {
    cartridgeId: "chip8/toctou-bad",
    get sha256() {
      reads += 1;
      return reads === 1 ? realSha : badSha;
    },
  };
  const flipBadRes = verifyPinnedEntrySha256(flippingToBad, badSha, null);
  assert.equal(reads, 1, "expected exactly 1 read of entry.sha256");
  assert.equal(flipBadRes.ok, false);
  assert.match(flipBadRes.reason, /pinned sha256 mismatch/);

  let undefReads = 0;
  const flippingToUndef = {
    cartridgeId: "chip8/toctou-undef",
    get sha256() {
      undefReads += 1;
      return undefReads === 1 ? realSha : undefined;
    },
  };
  const flipUndefRes = verifyPinnedEntrySha256(flippingToUndef, badSha, null);
  assert.equal(undefReads, 1, "expected exactly 1 read of entry.sha256");
  assert.equal(flipUndefRes.ok, false);
  assert.match(flipUndefRes.reason, /pinned sha256 mismatch/);

  // Hostile Symbol or non-string expectedShaPrefix MUST fail closed without throwing TypeError.
  const validEntry = { cartridgeId: "chip8/base-smoke", sha256: realSha };
  for (const hostilePrefix of [Symbol("x"), 123, false, {}, "not-a-hex-prefix", "abc"]) {
    const res = verifyPinnedEntrySha256(validEntry, realSha, hostilePrefix);
    assert.equal(res.ok, false);
    assert.match(res.reason, /invalid deep-link sha256 prefix/);

    const prefixRes = verifyShaPrefix(realSha, hostilePrefix);
    assert.equal(prefixRes.ok, false);
    assert.match(prefixRes.reason, /invalid sha256 prefix/);
  }
});

test("all 105 bundled cartridges across all 25 systems carry valid 64-hex sha256 pins that pass verifyPinnedEntrySha256 (oracle: R6 25/25 zero regression)", () => {
  const shaRe = /^[0-9a-f]{64}$/;
  const seenCarts = new Set();

  // 3 CHIP-8 family smoke fixtures + 76 CC0-1.0 archive cartridges = 79.
  const chip8Manifest = JSON.parse(
    fs.readFileSync(path.join(platformsDir, "fixtures/chip8/manifest.json"), "utf8"),
  );
  for (const entry of chip8Manifest) {
    assert.match(entry.sha256, shaRe, `invalid sha256 for ${entry.cartridgeId}`);
    assert.equal(verifyPinnedEntrySha256(entry, entry.sha256, null).ok, true);
    seenCarts.add(entry.cartridgeId);
  }
  const chip8Archive = JSON.parse(
    fs.readFileSync(path.join(platformsDir, "notices/chip8-archive.json"), "utf8"),
  );
  for (const entry of chip8Archive.cartridges) {
    assert.match(entry.sha256, shaRe, `invalid sha256 for ${entry.cartridgeId}`);
    assert.equal(verifyPinnedEntrySha256(entry, entry.sha256, null).ok, true);
    seenCarts.add(entry.cartridgeId);
  }

  // 26 standard console positive fixtures across the remaining 22 systems.
  const stdDirs = [
    "wasm4",
    "tic80",
    "uxn",
    "zmachine",
    "glulx",
    "pico8",
    "microw8",
    "pyxel",
    "vircon32",
    "liko12",
    "zzt",
    "makecode-arcade",
    "lowres-nx",
    "nes",
    "gb",
    "gba",
    "dos",
    "snes",
    "genesis",
    "psx",
    "n64",
  ];
  let stdCount = 0;
  for (const dir of stdDirs) {
    const entries = JSON.parse(
      fs.readFileSync(path.join(platformsDir, `fixtures/${dir}/manifest.json`), "utf8"),
    );
    for (const entry of entries) {
      if (entry?.quirks?.negativeFixture === true) continue;
      assert.match(entry.sha256, shaRe, `invalid sha256 for ${entry.cartridgeId}`);
      assert.equal(verifyPinnedEntrySha256(entry, entry.sha256, null).ok, true);
      seenCarts.add(entry.cartridgeId);
      stdCount += 1;
    }
  }
  assert.equal(stdCount, 26, "expected 26 positive standard console fixtures");
  assert.equal(seenCarts.size, 105, "expected 105/105 bundled verified cartridges with valid sha256 pins");
});

test("system.mjs formatRuntimeClassification renders honest cartridge-machine badges, upstream names, tiers, and #21467 disclosure across all 25 systems (oracle: #32083 system console honesty)", () => {
  const html = fs.readFileSync(path.resolve(here, "../../system/index.html"), "utf8");
  assert.match(html, /id="runtime-classification"/);
  assert.match(html, /id="classification-badge"/);
  assert.match(html, /id="compatibility-meta"/);
  assert.match(html, /id="compatibility-scope"/);

  for (const sys of defaultRegistry.list()) {
    const info = formatRuntimeClassification(sys);
    assert.equal(info.runtimeKind, "cartridge-machine", sys.systemId);
    assert.equal(info.rocAppPlatform, false, sys.systemId);
    assert.match(info.badge, /^Cartridge Machine/, sys.systemId);
    assert.doesNotMatch(info.badge, /ID\/Roc App Platform/i, sys.systemId);
    assert.ok(info.meta.includes(sys.compatibility.upstreamName), sys.systemId);
    assert.ok(info.meta.includes(sys.compatibility.tier), sys.systemId);
    assert.ok(info.meta.includes(sys.compatibility.guestFormat), sys.systemId);
    assert.ok(
      info.scope.includes("Not an ID app platform (promotion requires #21467 conformance)."),
      sys.systemId,
    );
    assert.doesNotMatch(
      info.scope,
      /ID\/Roc/i,
      `${sys.systemId}: scope must not contain stale ID/Roc display wording: ${info.scope}`,
    );
    const nonPlatHits = info.scope.match(/not an id(?:\/roc)? app/gi) || [];
    assert.equal(
      nonPlatHits.length,
      1,
      `${sys.systemId}: duplicate non-platform phrasing in scope: ${info.scope}`,
    );
  }

  // Regression: chip8 and other non-ID-platform adapters deduplicate trailing "not an ID app platform."
  // cleanly with zero duplicate notices and zero "ID/Roc" strings.
  const chip8Info = formatRuntimeClassification(defaultRegistry.get("chip8"));
  assert.doesNotMatch(chip8Info.scope, /ID\/Roc/i);
  assert.equal((chip8Info.scope.match(/not an id(?:\/roc)? app/gi) || []).length, 1);
  assert.ok(
    chip8Info.scope.endsWith("Not an ID app platform (promotion requires #21467 conformance)."),
    `chip8 scope unexpected: ${chip8Info.scope}`,
  );

  // Standalone non-platform scope strings (both current "ID" and legacy "ID/Roc") deduplicate cleanly.
  for (const rawScope of ["Not an ID app platform.", "Not an ID/Roc app platform."]) {
    const standalone = formatRuntimeClassification({
      systemId: "example",
      displayName: "Example",
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      compatibility: {
        upstreamName: "Example",
        tier: "clean-room-subset",
        guestFormat: ".ex",
        scope: rawScope,
      },
    });
    assert.equal(
      standalone.scope,
      "Not an ID app platform (promotion requires #21467 conformance).",
    );
  }

  // Verified ID app platform fallback omits "Roc" across badge, meta, and scope.
  const verifiedFallback = formatRuntimeClassification({
    systemId: "verified-example",
    displayName: "Verified Example",
    runtimeKind: "id-roc-platform",
    rocAppPlatform: true,
    compatibility: {
      upstreamName: "Verified Example",
      tier: "id-roc-catalog",
      guestFormat: ".wasm",
      scope: "",
    },
  });
  assert.equal(verifiedFallback.badge, "ID App Platform");
  assert.equal(verifiedFallback.scope, "Verified ID app execution platform (#21467).");
  assert.doesNotMatch(verifiedFallback.badge, /ID\/Roc/i);
  assert.doesNotMatch(verifiedFallback.meta, /ID\/Roc/i);
  assert.doesNotMatch(verifiedFallback.scope, /ID\/Roc/i);
});

test("platform.mjs and store/store.mjs tail-stripping helpers deduplicate #21467 notices in bounded linear time (oracle: P5 I4 ReDoS & dedup regression)", async () => {
  const { stripDuplicateNonPlatformClause } = await import("../platform.mjs");
  const storeSrc = fs.readFileSync(path.resolve(here, "../../store/store.mjs"), "utf8");
  const startMarker = "// BEGIN_NON_PLATFORM_NOTICE_HELPERS";
  const endMarker = "// END_NON_PLATFORM_NOTICE_HELPERS";
  const start = storeSrc.indexOf(startMarker);
  const end = storeSrc.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, "missing non-platform notice helper markers in store/store.mjs");
  const storeHelperCode = storeSrc.slice(start, end);
  const { stripTrailingNonPlatformNotice } = await import(
    "data:text/javascript;base64," + Buffer.from(storeHelperCode).toString("base64")
  );

  for (const [name, fn] of [
    ["platform.mjs stripDuplicateNonPlatformClause", stripDuplicateNonPlatformClause],
    ["store/store.mjs stripTrailingNonPlatformNotice", stripTrailingNonPlatformNotice],
  ]) {
    assert.equal(
      fn("Runs carts. Not an ID app platform (promotion requires #21467 conformance)."),
      "Runs carts.",
      `${name}: strips trailing #21467 notice`,
    );
    assert.equal(
      fn("Not an ID/Roc app execution platform (promotion requires #21467 conformance)."),
      "",
      `${name}: strips standalone legacy notice`,
    );
    const probes = [
      "a" + " ".repeat(100000) + "not an ID app platform!",
      "not an ID app platform" + " ".repeat(50000) + "!",
    ];
    for (const probe of probes) {
      const t0 = performance.now();
      fn(probe);
      const elapsedMs = performance.now() - t0;
      assert.ok(elapsedMs < 50, `${name}: ReDoS probe took ${elapsedMs.toFixed(2)} ms`);
    }
  }
});

test("each CHIP-8 cabinet selects only its approved profile and can find the creator (#31684)", () => {
  const { cartridges } = JSON.parse(
    fs.readFileSync(path.join(platformsDir, "notices/chip8-archive.json"), "utf8"),
  );
  for (const [systemId, count] of [["chip8", 40], ["superchip", 17], ["xochip", 19]]) {
    const rows = filterUnifiedCatalog({ systemId, builtIn: cartridges });
    assert.equal(rows.length, count);
    assert.ok(rows.every((row) => matchesChip8Profile(row, systemId) && row.profileId === systemId));
    assert.equal(filterUnifiedCatalog({ scope: "all", systemId, builtIn: cartridges }).length, 76);
    const hits = filterUnifiedCatalog({ systemId, builtIn: cartridges, query: rows[0].creator });
    assert.ok(hits.some((row) => row.cartridgeId === rows[0].cartridgeId));
  }
  const wrong = { systemId: "chip8", cartridgeId: "chip8/bad", profileId: "xochip" };
  assert.equal(matchesChip8Profile(wrong, "chip8"), false);
  assert.equal(matchesChip8Profile(wrong, "xochip"), false);
  assert.equal(matchesChip8Profile({ systemId: "chip8" }, "chip8"), false);
  assert.equal(matchesChip8Profile({ systemId: "xochip", isVendored: true }, "xochip"), true);
  assert.equal(matchesChip8Profile({ systemId: "unknown", profileId: "unknown" }, "unknown"), false);
});

test("CHIP-8 instruction budgets and independent timer edges with breakpoints (#31684)", () => {
  const sys = { systemId: "chip8", capabilities: { stepMode: "instruction" } };
  const profile = { defaultTickrate: 10 };
  assert.equal(chip8FrameBudget({ tickrate: 10000 }, profile), 1000);
  assert.equal(chip8FrameBudget({ tickrate: null }, profile), 10);
  assert.equal(chip8FrameBudget({ tickrate: 7 }, profile), 7);
  const calls = [];
  const adapter = {
    getRecords: () => ({ tickrate: 3 }),
    step(n) { calls.push(["step", n]); return { ok: true }; },
    tickTimer(n) { calls.push(["tick", n]); return { ok: true }; },
  };
  const controller = {
    breakpoints: { list: () => [0x200] },
    checkBreakpointHit: () => ({ hit: false }),
  };
  runFrameWithBreakpoints(adapter, sys, controller);
  assert.deepEqual(calls, [["step", 1], ["step", 1], ["step", 1], ["tick", 1]]);
  calls.length = 0;
  controller.checkBreakpointHit = () => ({ hit: true });
  assert.equal(runFrameWithBreakpoints(adapter, sys, controller).bpHit.hit, true);
  assert.deepEqual(calls, [["step", 1]]);
  assert.equal(tickChip8Once(adapter, sys, true).ok, false);
  assert.equal(tickChip8Once(adapter, { systemId: "wasm4" }, false).ok, false);
  assert.equal(tickChip8Once(adapter, sys, false).ok, true);
  assert.deepEqual(calls, [["step", 1], ["tick", 1]]);
});
