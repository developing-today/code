import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";

import { checkSpdxPolicy } from "../../platforms/system-registry.mjs";
import { validateCartridgeManifest } from "../../platforms/cartridge-manifest.mjs";
import { extractSafeNoticeEntry, renderNoticesDom } from "../../platforms/notices-panel.mjs";
import { storeActor, storeResponse } from "../../src/store.mjs";
import { catalogDb } from "../catalog-db.mjs";

import {
  FORBIDDEN_BRANCH_OR_TAG_REF_RE,
  NEW_RETRO_SYSTEMS,
  createFakeDocument,
  createMemoryStorage,
  createSyntheticCartridgeRepo,
  dynamicImportRepo,
  instantiateAdapter,
  isCommitPinnedGitHubUrl,
  isVendorMirrorUrl,
  readJson,
  repoPath,
  runOfflineVendorDiscovery,
  runPython,
  sampleCartridgeManifest,
  sha256Bytes,
} from "./_helpers.mjs";

// ---------------------------------------------------------------------------
// #3352 CLI Strictness: vendor_sync.py
// ---------------------------------------------------------------------------
test("Boundary: vendor_sync.py enforces #3352 strict CLI argument contract (oracle: F3 / #3352)", () => {
  const cases = [
    { args: ["--check", "--nonexistent-flag"], pattern: /--nonexistent-flag|unrecognized/i },
    { args: ["--check", "--sources-file"], pattern: /--sources-file|expected one argument/i },
    { args: ["--check", "stray-positional"], pattern: /stray-positional|unrecognized/i },
  ];
  for (const { args, pattern } of cases) {
    const res = runPython("pkgs/id/scripts/vendor_sync.py", args);
    assert.equal(res.status, 2, `vendor_sync.py ${args.join(" ")} must exit 2 (got ${res.status}): ${res.stderr}`);
    assert.doesNotMatch(res.stderr, /Traceback \(most recent call last\)/, "CLI usage error must not print Python traceback");
    assert.match(res.stderr, pattern, `stderr must name offending argument/usage error for ${args.join(" ")}`);
  }
});

// ---------------------------------------------------------------------------
// #3352 CLI Strictness: check_licenses.py & import_chip8_archive.py
// ---------------------------------------------------------------------------
test("Boundary: check_licenses.py and import_chip8_archive.py reject unknown flags, valueless options, and stray positionals (oracle: F2, F7 / #3352)", () => {
  const cases = [
    { script: "pkgs/id/scripts/check_licenses.py", args: ["--check", "--bogus-flag"], pattern: /--bogus-flag|unrecognized/i },
    { script: "pkgs/id/scripts/check_licenses.py", args: ["--check", "--notices-dir"], pattern: /--notices-dir|expected one argument/i },
    { script: "pkgs/id/scripts/check_licenses.py", args: ["--check", "stray-positional"], pattern: /stray-positional|unrecognized/i },
    { script: "pkgs/id/apps/chip8/scripts/import_chip8_archive.py", args: ["--verify", "--bogus-flag"], pattern: /--bogus-flag|unrecognized/i },
    { script: "pkgs/id/apps/chip8/scripts/import_chip8_archive.py", args: ["--verify", "--manifest"], pattern: /--manifest|expected one argument/i },
    { script: "pkgs/id/apps/chip8/scripts/import_chip8_archive.py", args: ["--verify", "stray-positional"], pattern: /stray-positional|unrecognized/i },
  ];
  for (const { script, args, pattern } of cases) {
    const res = runPython(script, args);
    assert.equal(res.status, 2, `${script} ${args.join(" ")} must exit 2 (got ${res.status}): ${res.stderr}`);
    assert.doesNotMatch(res.stderr, /Traceback \(most recent call last\)/, `${script} must not print Python traceback`);
    assert.match(res.stderr, pattern, `${script} stderr must name offending argument/usage error for ${args.join(" ")}`);
  }
});

// ---------------------------------------------------------------------------
// SPDX Commercial-Safe Policy Rejections
// ---------------------------------------------------------------------------
test("Boundary: checkSpdxPolicy hard-rejects copyleft, NC, source-available, proprietary, and unknown licenses (oracle: F1, F2)", () => {
  const forbidden = [
    "GPL-2.0-only",
    "GPL-3.0-or-later",
    "LGPL-2.1-only",
    "AGPL-3.0-only",
    "CC-BY-NC-4.0",
    "CC-BY-NC-SA-4.0",
    "SSPL-1.0",
    "BUSL-1.1",
    "CommonsClause",
    "Proprietary",
    "Unlicensed",
    "UNKNOWN",
    "MIT AND GPL-3.0-only",
    "",
  ];
  for (const expr of forbidden) {
    const res = checkSpdxPolicy(expr);
    assert.equal(res.ok, false, `checkSpdxPolicy MUST reject '${expr}'`);
  }
});

// ---------------------------------------------------------------------------
// Cartridge Manifest Boundary Rejections
// ---------------------------------------------------------------------------
test("Boundary: validateCartridgeManifest rejects non-SHA vendorRevision, branch/tag vendorUrl, invalid licenseState, and prototype pollution (oracle: F2, F8 / Contract #2)", () => {
  const badCases = [
    { label: "short vendorRevision", patch: { vendorRevision: "abc1234" } },
    { label: "uppercase vendorRevision", patch: { vendorRevision: "A".repeat(40) } },
    { label: "branch vendorUrl", patch: { vendorUrl: "https://github.com/developing-today-vendored/x/tree/main" } },
    { label: "javascript vendorUrl", patch: { vendorUrl: "javascript:alert(1)" } },
    { label: "invalid licenseState", patch: { licenseState: "verified-ish" } },
    { label: "forbidden GPL spdx", patch: { spdx: "GPL-3.0-only" } },
  ];
  for (const { label, patch } of badCases) {
    const res = validateCartridgeManifest(sampleCartridgeManifest(patch));
    assert.equal(res.ok, false, `validateCartridgeManifest MUST reject ${label}`);
  }

  // Prototype pollution key via JSON.parse
  const polluted = JSON.parse('{"__proto__":{"polluted":true}}');
  Object.assign(polluted, sampleCartridgeManifest());
  const pollRes = validateCartridgeManifest(polluted);
  assert.equal(pollRes.ok, false, "validateCartridgeManifest MUST reject __proto__ key");
});

// ---------------------------------------------------------------------------
// Zero-Loss Guard: Replacement/Rename Still Fails Even If Count Increases
// ---------------------------------------------------------------------------
test("Boundary: zero-loss guard fails closed if a tracked cartridge is replaced by two new cartridges (count grows, ID lost) (oracle: F5)", (t) => {
  const syn = createSyntheticCartridgeRepo(t, { name: "replace-guard-carts" });
  const sourcesConfig = {
    schema: "id.vendor-sources/v1",
    vendorOrg: "developing-today-vendored",
    sources: [
      {
        id: "replace-guard-carts",
        kind: "cartridge",
        systemId: "chip8",
        upstreamOwner: "example-org",
        upstreamRepo: "replace-guard-carts",
        defaultBranch: "main",
        vendorRepo: "replace-guard-carts",
        declaredSpdx: "MIT",
        copyleftFamily: "none",
        licenseFile: "LICENSE",
        licenseEvidence: "Synthetic MIT test repo.",
        discovery: {
          mode: "glob",
          includePatterns: ["roms/*.ch8"],
          excludePatterns: [],
        },
      },
    ],
  };

  const init = runOfflineVendorDiscovery({
    repoDir: syn.repoDir,
    sourcesConfig,
    commitSha: syn.commitSha,
  });
  assert.equal(init.ok, true, `initial discovery failed: ${JSON.stringify(init)}`);
  assert.equal(init.lock.sources["replace-guard-carts"].cartridgeCount, 2);

  // Remove alpha.ch8 and add gamma.ch8 + delta.ch8 (total increases from 2 to 3, but alpha is lost)
  const nextSha = syn.commitChange((dir) => {
    fs.unlinkSync(path.join(dir, "roms", "alpha.ch8"));
    fs.writeFileSync(path.join(dir, "roms", "gamma.ch8"), Uint8Array.from([0x00, 0xe0, 0x62, 0x03]));
    fs.writeFileSync(path.join(dir, "roms", "delta.ch8"), Uint8Array.from([0x00, 0xe0, 0x63, 0x04]));
  }, "Replace alpha with gamma and delta");

  const update = runOfflineVendorDiscovery({
    repoDir: syn.repoDir,
    sourcesConfig,
    commitSha: nextSha,
    prevLock: init.lock,
  });
  assert.equal(update.lock.sources["replace-guard-carts"].cartridgeCount, 3, "new commit should discover 3 cartridges");
  assert.equal(
    update.zeroLossOk,
    false,
    "zero-loss guard MUST fail even when net cartridge count increases if any tracked ID is lost",
  );
  assert.match(update.zeroLossErrors.join("\n"), /alpha/i, "zero-loss error must name lost cartridge 'alpha'");
});

// ---------------------------------------------------------------------------
// First-Load Notice & Notices Panel XSS / Corrupted Storage Boundaries
// ---------------------------------------------------------------------------
test("Boundary: first-load-notice handles throwing storage gracefully and blocks XSS/javascript: URLs (oracle: F10, F11, F12, F13)", async () => {
  const mod = await dynamicImportRepo("pkgs/id-explorer/platforms/first-load-notice.mjs");
  const throwingStorage = {
    getItem() { throw new Error("QuotaExceededError"); },
    setItem() { throw new Error("QuotaExceededError"); },
    removeItem() { throw new Error("QuotaExceededError"); },
  };

  assert.equal(mod.isFirstLoadNoticeHidden(throwingStorage), false, "throwing storage must default to not hidden");
  assert.doesNotThrow(() => mod.setFirstLoadNoticeHidden(true, throwingStorage), "setFirstLoadNoticeHidden must not throw on storage error");

  const { document } = createFakeDocument();
  const container = document.createElement("div");
  document.body.appendChild(container);
  const storage = createMemoryStorage();

  mod.showWebNoticeToast({
    container,
    title: "<img src=x onerror=alert(1)>",
    license: "MIT",
    author: "<script>evil()</script>",
    copyright: "Copyright Test",
    sourceUrl: "javascript:alert(1)",
    vendorUrl: "data:text/html,<script>alert(2)</script>",
    autoDismissMs: 250,
    storage,
  });

  assert.equal(document.innerHTMLWrites, 0, "first-load-notice must never write innerHTML");
  for (const a of container.querySelectorAll("a")) {
    const href = a.getAttribute("href") ?? "";
    assert.doesNotMatch(href, /^\s*(?:javascript|data|vbscript):/i, `unsafe href rendered: ${href}`);
  }
  const dismissBtn = container.querySelectorAll("button").find((b) => /dismiss|close/i.test(b.textContent));
  if (dismissBtn) dismissBtn.click();

  // Also check notices-panel rejects unsafe vendorUrl
  const safeNotice = extractSafeNoticeEntry({
    systemId: "chip8",
    component: "Test",
    spdx: "MIT",
    attribution: "Test",
    upstreamUrl: "javascript:alert(1)",
    vendorUrl: "javascript:alert(2)",
  });
  assert.equal(safeNotice.upstreamUrl, null);
  assert.equal(safeNotice.vendorUrl ?? null, null);
  const dom = renderNoticesDom([safeNotice], document);
  assert.equal(document.innerHTMLWrites, 0);
  assert.ok(dom);
});

// ---------------------------------------------------------------------------
// Adapter readMemory() Out-of-Bounds / Negative / NaN Clamping
// ---------------------------------------------------------------------------
test("Boundary: adapter.readMemory() clamps negative, OOB, zero-length, and NaN offsets safely on a loaded adapter (oracle: F16 / Contract #4)", async () => {
  const ticMod = await dynamicImportRepo("pkgs/id-explorer/platforms/adapters/tic80.mjs");
  const adapter = instantiateAdapter(ticMod, "tic80");
  assert.equal(typeof adapter.readMemory, "function", "adapter must implement readMemory()");

  // Load a real valid fixture ROM so memorySize > 0 (no vacuous check)
  const romBytes = fs.readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/tic80/beacon.tic"));
  await adapter.load(romBytes);
  const { memorySize } = adapter.getDebugState();
  assert.ok(typeof memorySize === "number" && memorySize > 0, `loaded adapter must have memorySize > 0 (got ${memorySize})`);

  assert.equal(adapter.readMemory(memorySize, 16).length, 0, "readMemory(memorySize, 16) must return empty Uint8Array");
  assert.equal(adapter.readMemory(memorySize + 1024, 64).length, 0, "readMemory(memorySize + 1024, 64) must return empty Uint8Array");
  assert.equal(adapter.readMemory(memorySize - 4, 16).length, 4, "readMemory(memorySize - 4, 16) must clamp to 4 remaining bytes");
  assert.equal(adapter.readMemory(0, 0).length, 0, "readMemory(0, 0) must return empty Uint8Array");
  assert.equal(adapter.readMemory(0, -5).length, 0, "readMemory(0, -5) must return empty Uint8Array");

  const negOff = adapter.readMemory(-10, 16);
  assert.ok(negOff instanceof Uint8Array && negOff.length <= 16, "readMemory(-10, 16) must return a safe Uint8Array");

  const hugeLen = adapter.readMemory(0, memorySize + 9999);
  assert.ok(hugeLen instanceof Uint8Array && hugeLen.length <= memorySize, "readMemory(0, memorySize + 9999) must clamp to memorySize");

  for (const [offset, length] of [
    [Number.NaN, 16],
    [0, Number.NaN],
  ]) {
    const slice = adapter.readMemory(offset, length);
    assert.ok(slice instanceof Uint8Array, `readMemory(${offset}, ${length}) must return Uint8Array`);
    assert.ok(slice.length <= memorySize, `readMemory(${offset}, ${length}) must not exceed memorySize`);
  }
});

// ---------------------------------------------------------------------------
// Cartridge Publishing Boundary Rejections (with Positive Control)
// ---------------------------------------------------------------------------
test("Boundary: storeResponse accepts valid cartridge baseline and rejects invalid systemId, SPDX, licenseState, cartridgeSha256, and kind (oracle: F17 / Contract #5)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/sub", "dev@example.org", "owner@example.org", "dev@example.org");
  const origin = "https://id.test";
  const rev = "e".repeat(40);
  const romBytes = Uint8Array.from([0x00, 0xe0, 0x60, 0x01]);
  const romSha256 = sha256Bytes(romBytes);
  const romBase64 = Buffer.from(romBytes).toString("base64");

  const baseListing = {
    kind: "cartridge",
    name: "Valid Baseline Cart",
    namespace: actor.id,
    description: "Boundary test positive control",
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    systemId: "chip8",
    profileId: "chip8",
    spdx: "CC0-1.0",
    licenseState: "declared",
    cartridgeSha256: romSha256,
    upstreamUrl: `https://github.com/example-org/carts/blob/${rev}/a.ch8`,
    upstreamRevision: rev,
  };

  // Positive control: unmodified baseListing MUST succeed with HTTP 200
  const posResp = await storeResponse(
    new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: { origin, "content-type": "application/json" },
      body: JSON.stringify({
        op: "publish",
        listing: baseListing,
        filename: "good.ch8",
        base64: romBase64,
      }),
    }),
    db,
    actor,
    { fetch: () => new Response(null, { status: 404 }) },
  );
  assert.equal(posResp.status, 200, `positive control baseListing must return HTTP 200 (got ${posResp.status})`);

  const invalidCases = [
    { label: "unknown systemId", patch: { systemId: "nonexistent-console-99" }, errPattern: /systemId|system/i },
    { label: "forbidden GPL-3.0-only spdx", patch: { spdx: "GPL-3.0-only" }, errPattern: /spdx|license|policy|GPL/i },
    { label: "invalid licenseState", patch: { licenseState: "bogus-state" }, errPattern: /licenseState|license/i },
    { label: "invalid cartridgeSha256", patch: { cartridgeSha256: "not-a-valid-sha256" }, errPattern: /cartridgeSha256|sha256/i },
    { label: "invalid kind", patch: { kind: "bogus-kind" }, errPattern: /kind|app, platform, or cartridge/i },
  ];

  for (const { label, patch, errPattern } of invalidCases) {
    const resp = await storeResponse(
      new Request(`${origin}/try/store/api`, {
        method: "POST",
        headers: { origin, "content-type": "application/json" },
        body: JSON.stringify({
          op: "publish",
          listing: { ...baseListing, name: `Bad Cart (${label})`, ...patch },
          filename: "bad.ch8",
          base64: romBase64,
        }),
      }),
      db,
      actor,
      { fetch: () => new Response(null, { status: 404 }) },
    );
    assert.equal(resp.status, 400, `cartridge publish MUST reject ${label} with HTTP 400 (got ${resp.status})`);
    const body = await resp.json();
    assert.ok(typeof body.error === "string" && body.error.trim().length > 0, `${label}: 400 response must include non-empty JSON error`);
    assert.match(body.error, errPattern, `${label}: error '${body.error}' must reference rejected field/reason`);
  }
});

// ---------------------------------------------------------------------------
// New Retro VM Adapters Reject Corrupt / Empty / Oversized ROMs Cleanly
// ---------------------------------------------------------------------------
test("Boundary: new retro VM adapters (dos, snes, genesis, psx, n64) reject empty, oversized, and corrupt payloads cleanly (oracle: F18)", async () => {
  for (const sysId of NEW_RETRO_SYSTEMS) {
    const mod = await dynamicImportRepo(`pkgs/id-explorer/platforms/adapters/${sysId}.mjs`);
    const adapter = instantiateAdapter(mod, sysId);

    const emptyRes = await adapter.validate(new Uint8Array(0));
    assert.equal(emptyRes.ok, false, `${sysId}: validate(empty) must return ok: false`);

    const desc = adapter.describe();
    const maxRom = desc?.limits?.maxRomBytes ?? 65536;
    const oversized = new Uint8Array(Math.min(maxRom + 1, 20 * 1024 * 1024));
    if (oversized.length > maxRom) {
      const overRes = await adapter.validate(oversized);
      assert.equal(overRes.ok, false, `${sysId}: validate(oversized ${oversized.length}B > ${maxRom}B) must return ok: false`);
    }

    // Headered ROM formats (snes, genesis, psx, n64) must also reject 17-byte 0xFF garbage
    // (DOS .COM is a raw headerless x86 binary format where any 1..maxRomBytes payload is structurally valid)
    if (sysId !== "dos") {
      const garbage = new Uint8Array(17);
      garbage.fill(0xff);
      const corruptRes = await adapter.validate(garbage);
      assert.equal(corruptRes.ok, false, `${sysId}: validate(garbage) must return ok: false`);
    }
  }
});

// ---------------------------------------------------------------------------
// Source Link Validator: Every URL in packaged.json Must Be Strictly Commit-SHA Pinned
// ---------------------------------------------------------------------------
test("Boundary: packaged.json source/upstream/vendor URLs are non-empty and strictly 40-char commit-SHA pinned (oracle: F9, F10 / Contract #1)", () => {
  const packaged = readJson(repoPath("pkgs/id-explorer/src/packaged.json"));
  assert.ok(Array.isArray(packaged) && packaged.length > 0, "packaged.json must be non-empty");

  let checkedCount = 0;
  for (const app of packaged) {
    for (const field of ["sourceUrl", "upstreamSourceUrl", "vendorUrl"]) {
      const val = app[field];
      if (typeof val === "string" && val.length > 0) {
        checkedCount += 1;
        assert.doesNotMatch(
          val,
          FORBIDDEN_BRANCH_OR_TAG_REF_RE,
          `${app.id}.${field} must not reference branch/tag/short-SHA: ${val}`,
        );
        if (field === "vendorUrl") {
          assert.ok(
            isVendorMirrorUrl(val),
            `${app.id}.vendorUrl must be a commit-SHA pinned developing-today-vendored URL, got: ${val}`,
          );
        } else {
          assert.ok(
            isCommitPinnedGitHubUrl(val),
            `${app.id}.${field} must be a 40-char commit-SHA pinned GitHub URL, got: ${val}`,
          );
        }
      }
    }
  }
  assert.ok(
    checkedCount >= packaged.length,
    `expected at least ${packaged.length} source/vendor URLs checked in packaged.json, checked only ${checkedCount}`,
  );
});
