import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";

import {
  REPO_ROOT,
  repoPath,
  fileExists,
  readText,
  sha256Bytes,
  dynamicImportRepo,
  sampleCartridgeManifest,
  createFakeDocument,
} from "./_helpers.mjs";

const { validateCartridgeManifest } = await dynamicImportRepo(
  "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
);
const { defaultRegistry } = await dynamicImportRepo(
  "pkgs/id-explorer/platforms/system-registry.mjs",
);
const { buildCartRoute } = await dynamicImportRepo(
  "pkgs/id-explorer/platforms/console-switcher.mjs",
);
const { showSuperFirstLoadNotice } = await dynamicImportRepo(
  "pkgs/id-explorer/platforms/first-load-notice.mjs",
);
const {
  buildLocalCartridgeEntry,
  extractPublishedCartridgesFromStore,
} = await dynamicImportRepo("pkgs/id-explorer/system/system.mjs");
const { createDebuggerController } = await dynamicImportRepo(
  "pkgs/id-explorer/system/debugger-panel.mjs",
);
const { storeActor, storeResponse } = await dynamicImportRepo("pkgs/id-explorer/src/store.mjs");
const { catalogDb } = await dynamicImportRepo("pkgs/id-explorer/test/catalog-db.mjs");

function runPythonInline(code) {
  const res = spawnSync("python3", ["-I", "-c", code], {
    cwd: REPO_ROOT,
    encoding: "utf8",
  });
  return res;
}

// ---------------------------------------------------------------------------
// Finding 1: catalog.py SPDX license policy enforcement
// ---------------------------------------------------------------------------
test("Tier 5 #1: catalog.py rejects forbidden/non-allowlisted SPDX licenses in app.toml overrides and packaged.json (oracle: Tier 5 #1)", () => {
  const res = runPythonInline(`
import importlib.util, pathlib
spec = importlib.util.spec_from_file_location("catalog", "${repoPath("pkgs/id-explorer/catalog.py")}")
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

sha = "a" * 40
repo_root = pathlib.Path("${REPO_ROOT}")
app_dir = repo_root / "pkgs" / "id" / "apps" / "chip8"

for bad_spdx in ["GPL-3.0", "CC-BY-NC-4.0", "MIT AND GPL-3.0", "Proprietary", "<script>alert(1)</script>"]:
    try:
        mod.resolve_license_and_provenance({"license": {"spdx": bad_spdx}}, app_dir, repo_root, sha)
    except ValueError:
        pass
    else:
        raise AssertionError(f"resolve_license_and_provenance accepted {bad_spdx!r}")

    row = {
        "id": "chip8",
        "license": bad_spdx,
        "sourceCommit": sha,
        "sourcePath": "pkgs/id/apps/chip8",
        "sourceUrl": f"https://github.com/developing-today/code/tree/{sha}/pkgs/id/apps/chip8",
    }
    try:
        mod.validate_packaged_source_fields([row])
    except ValueError:
        pass
    else:
        raise AssertionError(f"validate_packaged_source_fields accepted {bad_spdx!r}")

ok_info = mod.resolve_license_and_provenance({"license": {"spdx": "MIT OR Apache-2.0"}}, app_dir, repo_root, sha)
assert ok_info["license"] == "MIT OR Apache-2.0"
print("OK")
`);
  assert.equal(res.status, 0, `catalog.py SPDX regression failed:\n${res.stdout}\n${res.stderr}`);
});

// ---------------------------------------------------------------------------
// Finding 2 & 3: check_licenses.py AND/OR AST, notice consistency, URL anchor, control chars
// ---------------------------------------------------------------------------
test("Tier 5 #2 & #3: check_licenses.py preserves AND/OR semantics, enforces declared/detected consistency, anchors GitHub URLs, and blocks control chars (oracle: Tier 5 #2/#3)", () => {
  const res = runPythonInline(`
import importlib.util
spec = importlib.util.spec_from_file_location("check_licenses", "${repoPath("pkgs/id/scripts/check_licenses.py")}")
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

assert mod.classify_license_state("MIT OR MPL-2.0", "MIT AND MPL-2.0") == "disagreement"
assert mod.classify_license_state("MIT OR Apache-2.0", "Apache-2.0 OR MIT") == "declared"

base = {
    "schema": "id.license-notice/v1",
    "systemId": "wasm4",
    "component": "demo",
    "spdx": "MIT",
    "upstreamUrl": "https://github.com/org/repo",
    "revision": "a" * 40,
    "licenseText": "MIT License",
    "attribution": "Example",
    "evidence": "LICENSE",
    "commercialUse": True,
    "copyleftFamily": "none",
}

for mutated in [
    {**base, "declaredSpdx": "MIT", "detectedSpdx": "Apache-2.0", "licenseState": "declared"},
    {**base, "declaredSpdx": "MIT OR MPL-2.0", "detectedSpdx": "MIT AND MPL-2.0", "licenseState": "declared"},
    {**base, "upstreamUrl": "https://github.com/org/repo\\nInjected: yes"},
    {**base, "revision": "abc123\\nInjected"},
]:
    try:
        mod.validate_notice(mutated, "test.json")
    except mod.PolicyError:
        pass
    else:
        raise AssertionError(f"validate_notice accepted invalid entry: {mutated!r}")

sha = "a" * 40
for bad_url in [
    f"https://github.com/org/repo/tree/v1.0.0/{sha}",
    f"https://github.com/org/repo/tree/develop/{sha}",
    f"https://user:pass@github.com/org/repo/tree/{sha}",
    f"https://raw.githubusercontent.com/org/repo/main/{sha}/rom.ch8",
]:
    try:
        mod.validate_commit_pinned_url(bad_url, sha, "vendorUrl", "test")
    except mod.PolicyError:
        pass
    else:
        raise AssertionError(f"validate_commit_pinned_url accepted {bad_url!r}")

print("OK")
`);
  assert.equal(res.status, 0, `check_licenses.py regression failed:\n${res.stdout}\n${res.stderr}`);
});

// ---------------------------------------------------------------------------
// Finding 3 & 5: vendor_sync.py lockfile host/SPDX, path traversal, config injection
// ---------------------------------------------------------------------------
test("Tier 5 #3 & #5: vendor_sync.py rejects tampered lockfile hosts/SPDX, inventory path traversal, and gh api config injection (oracle: Tier 5 #3/#5)", () => {
  const res = runPythonInline(`
import importlib.util, json, pathlib, tempfile
spec = importlib.util.spec_from_file_location("vendor_sync", "${repoPath("pkgs/id/scripts/vendor_sync.py")}")
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

sha = "a" * 40
bad_cfg = {
    "schema": mod.SOURCES_SCHEMA,
    "vendorOrg": "developing-today-vendored/../evil",
    "sources": [{
        "id": "demo",
        "kind": "cartridge",
        "systemId": "tic80",
        "upstreamOwner": "owner/../../other?x=1",
        "upstreamRepo": "..",
        "defaultBranch": "main --hostname evil.com",
        "vendorRepo": "repo/evil",
        "declaredSpdx": "MIT",
        "copyleftFamily": "none",
        "licenseFile": "LICENSE",
        "licenseEvidence": "MIT",
    }],
}
cfg_errs = mod.validate_sources_config(bad_cfg)
assert len(cfg_errs) >= 5, f"expected >=5 config errors, got {cfg_errs}"

good_cfg = {
    "schema": mod.SOURCES_SCHEMA,
    "vendorOrg": "developing-today-vendored",
    "sources": [{
        "id": "demo",
        "kind": "cartridge",
        "systemId": "tic80",
        "upstreamOwner": "org",
        "upstreamRepo": "repo",
        "defaultBranch": "main",
        "vendorRepo": "repo",
        "declaredSpdx": "BSD-2-Clause",
        "copyleftFamily": "none",
        "licenseFile": "LICENSE",
        "licenseEvidence": "BSD-2-Clause",
    }],
}
bad_lock = {
    "schema": mod.LOCK_SCHEMA,
    "vendorOrg": "developing-today-vendored",
    "sources": {
        "demo": {
            "id": "demo",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamUrl": f"https://evil.example/tree/v1.0.0/{sha}",
            "upstreamRevision": sha,
            "vendorUrl": f"https://github.com/developing-today-vendored/repo/tree/{sha}",
            "vendorRevision": sha,
            "declaredSpdx": "MIT",
            "detectedSpdx": "MIT",
            "licenseState": "declared",
            "cartridgeCount": 0,
            "cartridges": [],
        }
    },
}
lock_errs = mod.validate_lock_file(good_cfg, bad_lock)
assert any("must start with" in e for e in lock_errs), lock_errs
assert any("declaredSpdx" in e for e in lock_errs), lock_errs

with tempfile.TemporaryDirectory() as td:
    base = pathlib.Path(td)
    repo = base / "repo"
    repo.mkdir()
    (base / "outside.json").write_text('{"entries":[]}', encoding="utf-8")
    src = {
        "id": "chip8",
        "kind": "cartridge",
        "systemId": "chip8",
        "upstreamOwner": "JohnEarnest",
        "upstreamRepo": "chip8Archive",
        "vendorRepo": "chip8Archive",
        "declaredSpdx": "CC0-1.0",
        "discovery": {"mode": "manifest-json", "inventoryPath": "../outside.json"},
    }
    try:
        mod.discover_cartridges(src, [], sha, sha, "developing-today-vendored", lambda _: b"", repo_root=repo)
    except mod.PolicyError:
        pass
    else:
        raise AssertionError("discover_cartridges allowed ../outside.json")

print("OK")
`);
  assert.equal(res.status, 0, `vendor_sync.py regression failed:\n${res.stdout}\n${res.stderr}`);
});

// ---------------------------------------------------------------------------
// Finding 4: cartridge-manifest.mjs & import_chip8_archive.py
// ---------------------------------------------------------------------------
test("Tier 5 #4: cartridge-manifest.mjs rejects unpinned upstreamUrl/upstreamRevision, unpaired vendorUrl, branch/userinfo bypasses, and non-shippable licenseState (oracle: Tier 5 #4)", () => {
  const sha = "a".repeat(40);
  const badCases = [
    {
      label: "upstreamRevision=main + branch upstreamUrl",
      overrides: {
        upstreamRevision: "main",
        upstreamUrl: "https://github.com/org/repo/blob/main/roms/pong.ch8",
      },
    },
    {
      label: "vendorUrl without vendorRevision",
      overrides: {
        vendorUrl: `https://github.com/developing-today-vendored/repo/blob/${sha}/roms/pong.ch8`,
        vendorRevision: undefined,
      },
    },
    {
      label: "unanchored branch in vendorUrl",
      overrides: {
        vendorRevision: sha,
        vendorUrl: `https://github.com/developing-today-vendored/repo/tree/develop/blob/${sha}`,
      },
    },
    {
      label: "userinfo in vendorUrl",
      overrides: {
        vendorRevision: sha,
        vendorUrl: `https://user:pass@github.com/developing-today-vendored/repo/tree/${sha}`,
      },
    },
    {
      label: "userinfo in upstreamUrl",
      overrides: {
        upstreamRevision: sha,
        upstreamUrl: `https://user:pass@github.com/org/repo/tree/${sha}`,
      },
    },
    {
      label: "non-shippable licenseState=disagreement",
      overrides: { licenseState: "disagreement" },
    },
    {
      label: "non-shippable licenseState=unknown",
      overrides: { licenseState: "unknown" },
    },
  ];

  for (const tc of badCases) {
    const entry = sampleCartridgeManifest();
    for (const [k, v] of Object.entries(tc.overrides)) {
      if (v === undefined) delete entry[k];
      else entry[k] = v;
    }
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, false, `Expected rejection for ${tc.label}, got ok=true`);
  }
});

// ---------------------------------------------------------------------------
// Finding 6: store.mjs / super/main.mjs / player.mjs URL fallback & safeHttpUrl
// ---------------------------------------------------------------------------
test("Tier 5 #6: store.mjs, super/main.mjs, and player.mjs sanitize upstreamSourceUrl and sourceUrl independently and reject relative URLs (oracle: Tier 5 #6)", () => {
  const storeSrc = readText(repoPath("pkgs/id-explorer/store/store.mjs"));
  const superSrc = readText(repoPath("pkgs/id-explorer/super/main.mjs"));
  const playerSrc = readText(repoPath("pkgs/id-explorer/player/player.mjs"));

  assert.ok(
    storeSrc.includes("const safeUpstreamUrl = safeHttpUrl(p.upstreamSourceUrl)?.href || null;"),
    "store.mjs must sanitize upstreamSourceUrl with safeHttpUrl independently",
  );
  assert.ok(
    storeSrc.includes("const vendorUrl = safeHttpUrl(p.vendorUrl)?.href || null;"),
    "store.mjs must sanitize vendorUrl with safeHttpUrl (rejecting relative paths)",
  );
  assert.ok(
    superSrc.includes("safeNoticeHttpUrl(game.upstreamSourceUrl)||safeNoticeHttpUrl(game.sourceUrl)"),
    "super/main.mjs must sanitize upstreamSourceUrl and sourceUrl independently",
  );
  assert.ok(
    playerSrc.includes("safeExternalUrl(meta.upstreamSourceUrl) || safeExternalUrl(meta.sourceUrl)"),
    "player/player.mjs must sanitize upstreamSourceUrl and sourceUrl independently",
  );

  // Iter 2 regression: zero remaining short-circuits before sanitization across all 3 surfaces.
  const shortCircuitRe = /upstreamSourceUrl\s*\|\|\s*[a-zA-Z0-9_$.]*sourceUrl/;
  assert.doesNotMatch(storeSrc, shortCircuitRe, "store.mjs must not short-circuit upstreamSourceUrl || sourceUrl");
  assert.doesNotMatch(superSrc, shortCircuitRe, "super/main.mjs must not short-circuit upstreamSourceUrl || sourceUrl");
  assert.doesNotMatch(playerSrc, shortCircuitRe, "player/player.mjs must not short-circuit upstreamSourceUrl || sourceUrl");
});

// ---------------------------------------------------------------------------
// Finding 7: first-load-notice.mjs edge-triggered gamepad polling
// ---------------------------------------------------------------------------
test("Tier 5 #7: showSuperFirstLoadNotice gamepad polling ignores buttons already held on frame 1 (oracle: Tier 5 #7)", () => {
  const { document: doc, window: win } = createFakeDocument();
  const container = doc.createElement("div");
  let rafCb = null;
  let held = true;
  win.requestAnimationFrame = (cb) => {
    rafCb = cb;
    return 1;
  };
  win.cancelAnimationFrame = () => {
    rafCb = null;
  };
  win.navigator = {
    getGamepads: () => [{ buttons: [{ pressed: held, value: held ? 1 : 0 }] }],
  };

  let doneCount = 0;
  const handle = showSuperFirstLoadNotice({
    container,
    document: doc,
    window: win,
    storage: { getItem: () => null, setItem() {}, removeItem() {} },
    title: "Super Cabinet",
    autoDismissMs: 60000,
    onDone: () => {
      doneCount += 1;
    },
  });

  // Frame 1 with held button must NOT dismiss.
  assert.ok(typeof rafCb === "function");
  rafCb();
  assert.equal(handle.dismissed, false);
  assert.equal(doneCount, 0);

  // Frame 2 still held must NOT dismiss.
  rafCb();
  assert.equal(handle.dismissed, false);

  // Frame 3 release, Frame 4 press -> rising edge dismisses.
  held = false;
  rafCb();
  assert.equal(handle.dismissed, false);

  held = true;
  rafCb();
  assert.equal(handle.dismissed, true);
  assert.equal(doneCount, 1);
});

// ---------------------------------------------------------------------------
// Finding 8 (Challenger 2 #1): 5 new retro VMs wired in system.mjs with real files & cores
// ---------------------------------------------------------------------------
test("Tier 5 #8: dos, snes, genesis, psx, and n64 are wired in system.mjs FIXTURE_FILES and CORE_WASM_PATHS and load cleanly (oracle: Tier 5 #8)", async () => {
  const sysSrc = readText(repoPath("pkgs/id-explorer/system/system.mjs"));
  assert.ok(
    !sysSrc.includes("Select one of the 20 registered consoles above"),
    "system.mjs must not hardcode stale '20 registered consoles'",
  );
  assert.ok(
    sysSrc.includes("defaultRegistry.list().length"),
    "system.mjs must report dynamic registered console count",
  );

  const expectedRetro = [
    { id: "dos", fixture: "homebrew.com", core: "dos_core.wasm" },
    { id: "snes", fixture: "homebrew.sfc", core: "snes_core.wasm" },
    { id: "genesis", fixture: "homebrew.md", core: "genesis_core.wasm" },
    { id: "psx", fixture: "homebrew.exe", core: "psx_core.wasm" },
    { id: "n64", fixture: "homebrew.z64", core: "n64_core.wasm" },
  ];

  for (const vm of expectedRetro) {
    assert.ok(
      sysSrc.includes(`file: "${vm.fixture}"`),
      `system.mjs FIXTURE_FILES must include ${vm.id} fixture ${vm.fixture}`,
    );
    assert.ok(
      sysSrc.includes(`/try/platforms/fixtures/${vm.id}/core/${vm.core}`),
      `system.mjs CORE_WASM_PATHS must include ${vm.id} core ${vm.core}`,
    );
    const fixturePath = repoPath(`pkgs/id-explorer/platforms/fixtures/${vm.id}/${vm.fixture}`);
    const corePath = repoPath(`pkgs/id-explorer/platforms/fixtures/${vm.id}/core/${vm.core}`);
    assert.ok(fileExists(fixturePath), `Missing fixture on disk: ${fixturePath}`);
    assert.ok(fileExists(corePath), `Missing WASM core on disk: ${corePath}`);

    const mod = await dynamicImportRepo(`pkgs/id-explorer/platforms/adapters/${vm.id}.mjs`);
    const coreBytes = new Uint8Array(fs.readFileSync(corePath));
    const romBytes = new Uint8Array(fs.readFileSync(fixturePath));
    const adapter = mod.createAdapter({ coreWasmBytes: coreBytes });
    const loadRes = await adapter.load(romBytes);
    assert.equal(loadRes.ok, true, `${vm.id} adapter failed to load fixture with coreWasmBytes: ${JSON.stringify(loadRes)}`);
    adapter.eject();
  }
});

// ---------------------------------------------------------------------------
// Finding 9 (Challenger 2 #2): Upload size cap enforced against real maxRomBytes
// ---------------------------------------------------------------------------
test("Tier 5 #9: buildLocalCartridgeEntry enforces limits.maxRomBytes on real registry descriptors and handleUploadedFile checks file.size upfront (oracle: Tier 5 #9)", () => {
  for (const sysId of ["chip8", "wasm4", "dos", "snes", "n64"]) {
    const desc = defaultRegistry.get(sysId);
    assert.ok(desc && Number.isInteger(desc.limits?.maxRomBytes), `Missing maxRomBytes for ${sysId}`);
    const oversized = new Uint8Array(desc.limits.maxRomBytes + 1);
    const res = buildLocalCartridgeEntry(oversized, `too-big.${sysId}`, desc);
    assert.equal(res.ok, false, `Expected rom_too_large for ${sysId}`);
    assert.equal(res.code, "rom_too_large");
  }

  const sysSrc = readText(repoPath("pkgs/id-explorer/system/system.mjs"));
  const uploadIdx = sysSrc.indexOf("const handleUploadedFile = async (file) =>");
  const arrayBufIdx = sysSrc.indexOf("await file.arrayBuffer()", uploadIdx);
  const sizeCheckIdx = sysSrc.indexOf("file.size > maxBytes", uploadIdx);
  assert.ok(
    sizeCheckIdx > uploadIdx && sizeCheckIdx < arrayBufIdx,
    "handleUploadedFile must check file.size against maxRomBytes BEFORE file.arrayBuffer()",
  );
});

// ---------------------------------------------------------------------------
// Finding 10 (Challenger 2 #3): Published cartridge sanitization prevents buildCartRoute crash
// ---------------------------------------------------------------------------
test("Tier 5 #10: extractPublishedCartridgesFromStore sanitizes malicious slug, sha256, and romUrl so buildCartRoute never throws (oracle: Tier 5 #10)", () => {
  const extracted = extractPublishedCartridgesFromStore(
    [
      {
        id: "app-malicious-1",
        kind: "cartridge",
        systemId: "wasm4",
        slug: "../../evil/slug",
        cartridgeSha256: "ZZZZZZZZZZZZ",
        romUrl: "javascript:alert(1)",
        title: "Hostile Cart",
      },
    ],
    "wasm4",
  );
  assert.equal(extracted.length, 1);
  assert.equal(extracted[0].url, null);
  assert.equal(extracted[0].sha256, null);
  assert.doesNotThrow(() => buildCartRoute("wasm4", extracted[0].slug, extracted[0].sha256));
});

// ---------------------------------------------------------------------------
// Finding 11 (Challenger 2 #4): src/store.mjs & store/publish.mjs enforce developing-today-vendored vendorUrl
// ---------------------------------------------------------------------------
test("Tier 5 #11: storeResponse and publish.mjs reject non-vendored-org vendorUrl and accept developing-today-vendored commit-SHA URLs (oracle: Tier 5 #11)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/sub", "dev@example.org", "owner@example.org", "dev@example.org");
  const origin = "https://id.test";
  const sha = "a".repeat(40);
  const romBytes = Uint8Array.from([0x00, 0xe0, 0x60, 0x01]);
  const cartSha256 = sha256Bytes(romBytes);
  const romBase64 = Buffer.from(romBytes).toString("base64");
  const baseListing = {
    kind: "cartridge",
    name: "Tier5 Cart",
    namespace: actor.id,
    description: "Adversarial vendorUrl check",
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    systemId: "chip8",
    profileId: "chip8",
    spdx: "CC0-1.0",
    licenseState: "declared",
    cartridgeSha256: cartSha256,
    upstreamUrl: `https://github.com/org/repo/tree/${sha}`,
    upstreamRevision: sha,
    vendorRevision: sha,
  };

  const badVendorUrls = [
    `https://evil.example.com/repo/tree/${sha}`,
    `https://github.com/other-org/repo/tree/${sha}`,
    `https://github.com/developing-today-vendored/repo/tree/main`,
  ];

  for (const badVendorUrl of badVendorUrls) {
    const req = new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: { origin, "content-type": "application/json" },
      body: JSON.stringify({
        op: "publish",
        listing: { ...baseListing, vendorUrl: badVendorUrl },
        filename: "bad.ch8",
        base64: romBase64,
      }),
    });
    const res = await storeResponse(req, db, actor, { fetch: () => new Response(null, { status: 404 }) });
    assert.equal(res.status, 400, `Expected 400 for vendorUrl=${badVendorUrl}, got ${res.status}`);
  }

  const okReq = new Request(`${origin}/try/store/api`, {
    method: "POST",
    headers: { origin, "content-type": "application/json" },
    body: JSON.stringify({
      op: "publish",
      listing: {
        ...baseListing,
        vendorUrl: `https://github.com/developing-today-vendored/repo/tree/${sha}`,
      },
      filename: "good.ch8",
      base64: romBase64,
    }),
  });
  const okRes = await storeResponse(okReq, db, actor, { fetch: () => new Response(null, { status: 404 }) });
  assert.equal(okRes.status, 200, `Expected 200 for valid developing-today-vendored vendorUrl`);

  const publishSrc = readText(repoPath("pkgs/id-explorer/store/publish.mjs"));
  assert.ok(
    publishSrc.includes("VENDORED_GITHUB_COMMIT_PIN_RE"),
    "store/publish.mjs must enforce developing-today-vendored commit-SHA regex on vendorUrl",
  );
});

// ---------------------------------------------------------------------------
// Finding 12 (Challenger 2 #5): Live debugger focus preservation & stepOnce breakpoint check
// ---------------------------------------------------------------------------
test("Tier 5 #12: debugger stepOnce checks breakpoints and non-forced refresh preserves focused inputs (oracle: Tier 5 #12)", () => {
  const ctrl = createDebuggerController();
  ctrl.addBreakpoint("0x0204");
  const mockAdapter = {
    getDebugState: () => ({ pc: 0x0204, registers: { V0: 1 }, memorySize: 4096 }),
    readMemory: () => new Uint8Array(16),
  };
  const bpHit = ctrl.checkBreakpointHit(mockAdapter);
  assert.equal(bpHit.hit, true);
  assert.equal(bpHit.pc, 0x0204);
  assert.equal(ctrl.state.lastHitBp, 0x0204);

  const sysSrc = readText(repoPath("pkgs/id-explorer/system/system.mjs"));
  const stepFrameIdx = sysSrc.indexOf("function stepFrameOnce()");
  const stepInstrIdx = sysSrc.indexOf("function stepInstrOnce()", stepFrameIdx);
  const pauseIdx = sysSrc.indexOf("function pauseExecution()", stepInstrIdx);
  assert.ok(stepFrameIdx > 0 && stepInstrIdx > stepFrameIdx && pauseIdx > stepInstrIdx, "system.mjs must define stepFrameOnce() and stepInstrOnce()");
  const stepFrameBody = sysSrc.slice(stepFrameIdx, stepInstrIdx);
  const stepInstrBody = sysSrc.slice(stepInstrIdx, pauseIdx);
  assert.ok(
    stepFrameBody.includes("debuggerController.checkBreakpointHit(activeAdapter)"),
    "stepFrameOnce() must call debuggerController.checkBreakpointHit(activeAdapter)",
  );
  assert.ok(
    stepInstrBody.includes("debuggerController.checkBreakpointHit(activeAdapter)"),
    "stepInstrOnce() must call debuggerController.checkBreakpointHit(activeAdapter)",
  );

  const refreshIdx = sysSrc.indexOf("function refreshDebuggerPanel(force = false)");
  const refreshEnd = sysSrc.indexOf("function resolveSystemLeaderboardScope()", refreshIdx);
  assert.ok(refreshIdx > 0 && refreshEnd > refreshIdx, "system.mjs must define refreshDebuggerPanel(force = false)");
  const refreshBody = sysSrc.slice(refreshIdx, refreshEnd);
  assert.ok(
    refreshBody.includes("createDebuggerPanelView(") &&
      refreshBody.includes("debuggerPanelView.update(") &&
      !refreshBody.includes("replaceChildren("),
    "refreshDebuggerPanel must patch DOM in-place via createDebuggerPanelView.update() without mount.replaceChildren teardown",
  );
});

// ---------------------------------------------------------------------------
// Tier 5 Iter 2: URL dot-segments (/../, /%2e%2e/), trailing-dot hostnames
// (github.com.), raw.githubusercontent.com branch bypass, and embedded \n
// ---------------------------------------------------------------------------
test("Tier 5 Iter 2: dot-segments, trailing-dot hostnames, raw GitHub branch URLs, and embedded newlines are rejected across Python and JS validators (oracle: Tier 5 Iter 2)", async (t) => {
  const sha = "a".repeat(40);

  // 1. JS cartridge-manifest.mjs
  const badManifestUrls = [
    `https://github.com./org/repo/tree/develop/${sha}`,
    `https://raw.githubusercontent.com./org/repo/develop/${sha}/roms/pong.ch8`,
    `https://github.com/org/repo/tree/${sha}/../../tree/develop`,
    `https://github.com/org/repo/tree/${sha}/%2e%2e/%2e%2e/tree/develop`,
    `https://github.com/org/repo/tree/${sha}/%252e%252e/tree/develop`,
    `https://github.com/org/repo/tree/${sha}\\..\\develop`,
    `https://github.com/org/repo/tree/${sha}/roms/pong.ch8\nInjected`,
  ];
  for (const badUrl of badManifestUrls) {
    const upEntry = sampleCartridgeManifest({ upstreamUrl: badUrl, upstreamRevision: sha });
    assert.equal(validateCartridgeManifest(upEntry).ok, false, `cartridge-manifest.mjs must reject upstreamUrl=${badUrl}`);
    const venEntry = sampleCartridgeManifest({ vendorUrl: badUrl, vendorRevision: sha });
    assert.equal(validateCartridgeManifest(venEntry).ok, false, `cartridge-manifest.mjs must reject vendorUrl=${badUrl}`);
  }

  // 2. JS src/store.mjs publish API
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/iter2", "iter2@example.org", "owner@example.org", "iter2@example.org");
  const origin = "https://id.test";
  const romBytes = Uint8Array.from([0x00, 0xe0, 0x60, 0x01]);
  const cartSha256 = sha256Bytes(romBytes);
  const romBase64 = Buffer.from(romBytes).toString("base64");
  const baseListing = {
    kind: "cartridge",
    name: "Iter2 URL Check",
    namespace: actor.id,
    description: "Adversarial URL check",
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    systemId: "chip8",
    profileId: "chip8",
    spdx: "CC0-1.0",
    licenseState: "declared",
    cartridgeSha256: cartSha256,
    upstreamUrl: `https://github.com/org/repo/tree/${sha}`,
    upstreamRevision: sha,
    vendorRevision: sha,
  };
  for (const badField of [
    { upstreamUrl: `https://github.com./org/repo/tree/develop/${sha}` },
    { upstreamUrl: `https://github.com/org/repo/tree/${sha}/%2e%2e/%2e%2e/tree/develop` },
    { upstreamUrl: `https://github.com/org/repo/tree/${sha}/../../tree/develop` },
    { vendorUrl: `https://github.com./developing-today-vendored/repo/tree/develop/${sha}` },
    { vendorUrl: `https://github.com/developing-today-vendored/repo/tree/${sha}/%252e%252e/tree/develop` },
  ]) {
    const req = new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: { origin, "content-type": "application/json" },
      body: JSON.stringify({
        op: "publish",
        listing: { ...baseListing, ...badField },
        filename: "bad.ch8",
        base64: romBase64,
      }),
    });
    const res = await storeResponse(req, db, actor, { fetch: () => new Response(null, { status: 404 }) });
    assert.equal(res.status, 400, `store.mjs must reject ${JSON.stringify(badField)}, got ${res.status}`);
  }

  // 3. Python check_licenses.py, vendor_sync.py, import_chip8_archive.py
  const pyCheck = runPythonInline(`
import copy, json, sys
from pathlib import Path
sys.path.insert(0, "pkgs/id/scripts")
sys.path.insert(0, "pkgs/id/apps/chip8/scripts")
import check_licenses as cl
import vendor_sync as vs
import import_chip8_archive as imp

sha = "a" * 40
bad_urls = [
    f"https://github.com/org/repo/tree/{sha}/../../tree/develop",
    f"https://github.com/org/repo/tree/{sha}/../../../../evil/repo/tree/develop",
    f"https://github.com/org/repo/tree/{sha}/%2e%2e/%2e%2e/tree/develop",
    f"https://raw.githubusercontent.com/org/repo/{sha}/../../develop/rom.ch8",
    f"https://github.com./org/repo/tree/develop/{sha}",
    f"https://raw.githubusercontent.com./org/repo/develop/{sha}/rom.ch8",
    f"https://github.com/org/repo/tree/{sha}/roms/pong.ch8\\nInjected",
]
for u in bad_urls:
    try:
        cl.validate_commit_pinned_url(u, sha, "vendorUrl", "iter2")
    except cl.PolicyError:
        pass
    else:
        raise AssertionError(f"check_licenses accepted {u!r}")

cfg = {
    "schema": vs.SOURCES_SCHEMA,
    "vendorOrg": "developing-today-vendored",
    "sources": [{
        "id": "demo", "kind": "cartridge", "systemId": "tic80",
        "upstreamOwner": "org", "upstreamRepo": "repo", "defaultBranch": "main",
        "vendorRepo": "repo", "declaredSpdx": "MIT", "copyleftFamily": "none",
        "licenseFile": "LICENSE", "licenseEvidence": "MIT",
    }],
}
for bad_vurl in (
    f"https://github.com/developing-today-vendored/repo/tree/{sha}/../../../../evil/repo/tree/develop",
    f"https://github.com/developing-today-vendored/repo/tree/{sha}/%2e%2e/%2e%2e/tree/develop",
    f"https://github.com./developing-today-vendored/repo/tree/develop/{sha}",
):
    lock = {
        "schema": vs.LOCK_SCHEMA,
        "vendorOrg": "developing-today-vendored",
        "sources": {
            "demo": {
                "kind": "cartridge", "systemId": "tic80",
                "upstreamRevision": sha, "vendorRevision": sha,
                "upstreamUrl": f"https://github.com/org/repo/tree/{sha}",
                "vendorUrl": bad_vurl,
                "declaredSpdx": "MIT", "detectedSpdx": "MIT", "licenseState": "declared",
                "cartridgeCount": 0, "cartridges": [],
            }
        },
    }
    errs = vs.validate_lock_file(cfg, lock)
    assert errs, f"vendor_sync accepted {bad_vurl!r}"

manifest = json.loads(imp.DEFAULT_MANIFEST.read_text(encoding="utf-8"))
sample = manifest["cartridges"][0]
eid = imp.extract_upstream_id(sample["upstreamUrl"])
rom_bytes = (imp.DEFAULT_ROMS_DIR / f"{eid}.ch8").read_bytes()
vrev = imp.VENDOR_REVISION
for bad_vurl in (
    f"https://github.com/developing-today-vendored/chip8Archive/blob/{vrev}/../../../../evil/repo/blob/develop/roms/pong.ch8",
    f"https://github.com/developing-today-vendored/chip8Archive/blob/{vrev}/%2e%2e/roms/pong.ch8",
    f"https://github.com./developing-today-vendored/chip8Archive/tree/develop/{vrev}",
    f"https://raw.githubusercontent.com/developing-today-vendored/chip8Archive/develop/{vrev}/roms/pong.ch8",
    f"https://github.com/developing-today-vendored/chip8Archive/blob/{vrev}/roms/pong.ch8\\nInjected",
):
    bad = copy.deepcopy(sample)
    bad["vendorUrl"] = bad_vurl
    errs = imp.validate_manifest_entry(bad, rom_bytes)
    assert errs, f"import_chip8_archive accepted vendorUrl={bad_vurl!r}"
print("PY_ITER2_OK")
`);
  assert.equal(pyCheck.status, 0, `Python iter2 check failed: ${pyCheck.stderr}`);
  assert.match(pyCheck.stdout, /PY_ITER2_OK/);
});
