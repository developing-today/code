import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";

import { checkSpdxPolicy, defaultRegistry } from "../../platforms/system-registry.mjs";
import { assertAdapterContract, validateDiagnostics } from "../../platforms/adapter-contract.mjs";
import { validateCartridgeManifest } from "../../platforms/cartridge-manifest.mjs";
import { buildDiagnosticSnapshot, renderDiagnosticsText } from "../../platforms/diagnostics-panel.mjs";
import { extractSafeNoticeEntry, renderNoticesDom } from "../../platforms/notices-panel.mjs";
import { storeActor, storeResponse } from "../../src/store.mjs";
import { catalogDb } from "../catalog-db.mjs";

import {
  ALLOWED_LICENSE_STATES,
  CHILD_EPIC_GAMES,
  FORBIDDEN_BRANCH_OR_TAG_REF_RE,
  NEW_RETRO_SYSTEMS,
  SHA40_RE,
  SHA256_RE,
  createFakeDocument,
  createMemoryStorage,
  createSyntheticCartridgeRepo,
  createTempDir,
  dynamicImportRepo,
  fileExists,
  inspectWasmImports,
  instantiateAdapter,
  isCommitPinnedGitHubUrl,
  isVendorMirrorUrl,
  listFilesRecursive,
  readJson,
  readText,
  repoPath,
  runOfflineVendorDiscovery,
  runPython,
  sampleCartridgeManifest,
  sha256Bytes,
  sha256File,
} from "./_helpers.mjs";

// ---------------------------------------------------------------------------
// F1: Repo-level license reliance
// ---------------------------------------------------------------------------
test("F1: packaged.json & bundled.mjs inherit repo-level license metadata by default (oracle: F1 / Contract #1)", async () => {
  const packaged = readJson(repoPath("pkgs/id-explorer/src/packaged.json"));
  assert.ok(Array.isArray(packaged) && packaged.length >= 300, "packaged.json must list catalog apps");

  const validSources = new Set(["repo-default", "app-toml", "cartridge-manifest"]);
  let repoDefaultCount = 0;
  for (const app of packaged) {
    assert.equal(typeof app.license, "string", `${app.id}: missing license`);
    const spdxRes = checkSpdxPolicy(app.license);
    assert.equal(spdxRes.ok, true, `${app.id}: invalid SPDX '${app.license}' (${spdxRes.reason ?? ""})`);
    assert.ok(validSources.has(app.licenseSource), `${app.id}: unexpected licenseSource '${app.licenseSource}'`);
    if (app.licenseSource === "repo-default") {
      assert.equal(app.license, "MIT OR Apache-2.0", `${app.id}: repo-default must be MIT OR Apache-2.0`);
      repoDefaultCount += 1;
    }
    assert.ok(typeof app.author === "string" && app.author.trim().length > 0, `${app.id}: missing author`);
    assert.ok(typeof app.copyright === "string" && app.copyright.trim().length > 0, `${app.id}: missing copyright`);
  }
  assert.ok(repoDefaultCount > 0, "at least one in-repo app must inherit repo-default license");

  const { bundled } = await dynamicImportRepo("pkgs/id-explorer/src/bundled.mjs");
  const sample = bundled.find((x) => x.id === "chip8") ?? bundled[0];
  assert.ok(sample, "bundled catalog must be non-empty");
  assert.equal(typeof sample.license, "string", "bundled entry must expose license");
  assert.equal(typeof sample.author, "string", "bundled entry must expose author");
  assert.equal(typeof sample.copyright, "string", "bundled entry must expose copyright");
});

// ---------------------------------------------------------------------------
// F2: License ingest states (#22366/#22367)
// ---------------------------------------------------------------------------
test("F2: check_licenses.py --check passes and cartridge-manifest schema supports licenseState enum (oracle: F2 / Contract #2)", () => {
  const res = runPython("pkgs/id/scripts/check_licenses.py", ["--check"]);
  assert.equal(res.status, 0, `check_licenses.py --check failed:\n${res.combined}`);

  const schema = readJson(repoPath("pkgs/id-explorer/platforms/cartridge-manifest.schema.json"));
  const props = schema.properties ?? {};
  assert.ok(props.licenseState, "cartridge-manifest.schema.json must declare licenseState");
  assert.deepEqual(
    [...(props.licenseState.enum ?? [])].sort(),
    [...ALLOWED_LICENSE_STATES].sort(),
    "licenseState enum must match declared/detected/disagreement/unknown",
  );

  for (const state of ["declared", "detected"]) {
    const entry = sampleCartridgeManifest({ licenseState: state });
    const v = validateCartridgeManifest(entry);
    assert.equal(v.ok, true, `validateCartridgeManifest should accept shippable licenseState='${state}': ${v.errors?.join("; ")}`);
  }
  for (const state of ["disagreement", "unknown"]) {
    const entry = sampleCartridgeManifest({ licenseState: state });
    const v = validateCartridgeManifest(entry);
    assert.equal(v.ok, false, `validateCartridgeManifest must reject non-shippable licenseState='${state}'`);
  }
});

// ---------------------------------------------------------------------------
// F3: Automated cartridge & VM vendor sync
// ---------------------------------------------------------------------------
test("F3: vendor_sync.py, vendor_sources.json, and vendor_lock.json exist with developing-today-vendored org and SHA pins (oracle: F3)", () => {
  const scriptPath = repoPath("pkgs/id/scripts/vendor_sync.py");
  const sourcesPath = repoPath("pkgs/id/scripts/vendor_sources.json");
  const lockPath = repoPath("pkgs/id/scripts/vendor_lock.json");
  assert.ok(fileExists(scriptPath), "pkgs/id/scripts/vendor_sync.py must exist");
  assert.ok(fileExists(sourcesPath), "pkgs/id/scripts/vendor_sources.json must exist");
  assert.ok(fileExists(lockPath), "pkgs/id/scripts/vendor_lock.json must exist");

  const sourcesText = readText(sourcesPath);
  const sources = JSON.parse(sourcesText);
  assert.match(sourcesText, /developing-today-vendored/, "vendor_sources.json must target developing-today-vendored org");
  assert.ok(sources && typeof sources === "object", "vendor_sources.json must parse as object");

  const lock = readJson(lockPath);
  assert.ok(lock && typeof lock === "object", "vendor_lock.json must parse as object");
  const lockSources = Object.values(lock.sources ?? {});
  assert.ok(lockSources.length > 0, "vendor_lock.json must lock at least one source");
  for (const rec of lockSources) {
    assert.match(String(rec.upstreamRevision ?? ""), SHA40_RE, `${rec.id}: upstreamRevision must be 40-char hex`);
    assert.match(String(rec.vendorRevision ?? ""), SHA40_RE, `${rec.id}: vendorRevision must be 40-char hex`);
    assert.ok(isCommitPinnedGitHubUrl(rec.upstreamUrl), `${rec.id}: upstreamUrl must be SHA-pinned`);
    assert.ok(isVendorMirrorUrl(rec.vendorUrl), `${rec.id}: vendorUrl must be SHA-pinned developing-today-vendored URL`);
  }

  const checkRes = runPython("pkgs/id/scripts/vendor_sync.py", ["--check"]);
  assert.equal(checkRes.status, 0, `vendor_sync.py --check failed:\n${checkRes.combined}`);
});

// ---------------------------------------------------------------------------
// F4: Auto-discovery without manual per-cartridge registration
// ---------------------------------------------------------------------------
test("F4: vendor_sync.py auto-discovers cartridges and commit SHA from a synthetic local git repo without manual registration (oracle: F4)", (t) => {
  const syn = createSyntheticCartridgeRepo(t, { name: "autodiscover-carts" });
  const workDir = createTempDir(t, "id-e2e-vendor-f4-");
  const sourcesFile = path.join(workDir, "vendor_sources.json");
  const lockFile = path.join(workDir, "vendor_lock.json");

  const sourcesConfig = {
    schema: "id.vendor-sources/v1",
    vendorOrg: "developing-today-vendored",
    sources: [
      {
        id: "autodiscover-carts",
        kind: "cartridge",
        systemId: "chip8",
        upstreamOwner: "example-org",
        upstreamRepo: "autodiscover-carts",
        defaultBranch: "main",
        vendorRepo: "autodiscover-carts",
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

  const discovered = runOfflineVendorDiscovery({
    repoDir: syn.repoDir,
    sourcesConfig,
    commitSha: syn.commitSha,
  });
  assert.equal(discovered.ok, true, `offline discovery failed: ${JSON.stringify(discovered)}`);

  fs.writeFileSync(sourcesFile, JSON.stringify(sourcesConfig, null, 2));
  fs.writeFileSync(lockFile, JSON.stringify(discovered.lock, null, 2));

  const checkRes = runPython("pkgs/id/scripts/vendor_sync.py", [
    "--check",
    "--sources-file",
    sourcesFile,
    "--lock-file",
    lockFile,
    "--json",
  ]);
  assert.equal(checkRes.status, 0, `vendor_sync.py --check failed:\n${checkRes.combined}`);
  const summary = JSON.parse(checkRes.stdout);
  assert.equal(summary.ok, true);
  assert.equal(summary.totalCartridges, 2);

  const rec = discovered.lock.sources["autodiscover-carts"];
  assert.equal(rec.upstreamRevision, syn.commitSha, "lockfile must record exact 40-char HEAD commit SHA");
  const ids = rec.cartridges.map((c) => c.cartridgeId);
  assert.ok(ids.includes("chip8/alpha"), `lockfile must auto-discover chip8/alpha, got ${ids.join(", ")}`);
  assert.ok(ids.includes("chip8/beta"), `lockfile must auto-discover chip8/beta, got ${ids.join(", ")}`);
});

// ---------------------------------------------------------------------------
// F5: Zero-loss regression guard
// ---------------------------------------------------------------------------
test("F5: vendor_sync.py fails closed when an upstream update drops a previously tracked cartridge (oracle: F5)", (t) => {
  const syn = createSyntheticCartridgeRepo(t, { name: "zeroloss-carts" });

  const sourcesConfig = {
    schema: "id.vendor-sources/v1",
    vendorOrg: "developing-today-vendored",
    sources: [
      {
        id: "zeroloss-carts",
        kind: "cartridge",
        systemId: "chip8",
        upstreamOwner: "example-org",
        upstreamRepo: "zeroloss-carts",
        defaultBranch: "main",
        vendorRepo: "zeroloss-carts",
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

  const first = runOfflineVendorDiscovery({
    repoDir: syn.repoDir,
    sourcesConfig,
    commitSha: syn.commitSha,
  });
  assert.equal(first.ok, true, `initial discovery failed: ${JSON.stringify(first)}`);
  assert.equal(first.lock.sources["zeroloss-carts"].cartridgeCount, 2);

  // Remove previously tracked cartridge 'beta.ch8' in a new commit
  const nextSha = syn.commitChange((dir) => {
    fs.unlinkSync(path.join(dir, "roms", "beta.ch8"));
  }, "Drop beta cartridge");

  const second = runOfflineVendorDiscovery({
    repoDir: syn.repoDir,
    sourcesConfig,
    commitSha: nextSha,
    prevLock: first.lock,
  });
  assert.equal(second.zeroLossOk, false, "vendor_sync.py MUST fail closed when a tracked cartridge is lost");
  const errText = second.zeroLossErrors.join("\n");
  assert.match(errText, /REGRESSION_CARTRIDGE_LOST/i, "error output must flag cartridge loss regression");
  assert.match(errText, /beta/i, "error output must identify the lost cartridge");
});

// ---------------------------------------------------------------------------
// F6: Automated scheduled vendor pull workflow
// ---------------------------------------------------------------------------
test("F6: .github/workflows/vendor-sync.yml exists with schedule, workflow_dispatch, vendor_sync.py, and check_licenses.py (oracle: F6)", () => {
  const wfPath = repoPath(".github/workflows/vendor-sync.yml");
  assert.ok(fileExists(wfPath), ".github/workflows/vendor-sync.yml must exist");
  const yml = readText(wfPath);
  assert.match(yml, /\bschedule\s*:/, "workflow must define a schedule trigger");
  assert.match(yml, /\bcron\s*:/, "workflow schedule must specify cron");
  assert.match(yml, /\bworkflow_dispatch\s*:/, "workflow must support manual workflow_dispatch");
  assert.match(yml, /vendor_sync\.py/, "workflow must invoke vendor_sync.py");
  assert.match(yml, /check_licenses\.py/, "workflow must invoke check_licenses.py");
});

// ---------------------------------------------------------------------------
// F7: Unblock & import 36 S-CHIP + XO-CHIP ROMs (76 total)
// ---------------------------------------------------------------------------
test("F7: CHIP-8 archive imports all 76 vetted CC0-1.0 ROMs (40 chip8 + 17 superchip + 19 xochip) and --verify passes (oracle: F7)", () => {
  const manifestPath = repoPath("pkgs/id/apps/chip8/cartridges/manifest.json");
  assert.ok(fileExists(manifestPath), "pkgs/id/apps/chip8/cartridges/manifest.json must exist");
  const manifest = readJson(manifestPath);
  const entries = Array.isArray(manifest) ? manifest : (manifest.cartridges ?? manifest.entries ?? []);
  assert.ok(entries.length >= 76, `expected >= 76 vetted CHIP-8 ROMs, found ${entries.length}`);

  const byProfile = { chip8: 0, superchip: 0, xochip: 0 };
  for (const e of entries) {
    assert.equal(e.spdx, "CC0-1.0", `${e.cartridgeId ?? e.id}: expected CC0-1.0`);
    const p = e.profileId ?? e.profile;
    if (p in byProfile) byProfile[p] += 1;
  }
  assert.equal(byProfile.chip8, 40, `expected 40 chip8 ROMs, got ${byProfile.chip8}`);
  assert.equal(byProfile.superchip, 17, `expected 17 superchip ROMs, got ${byProfile.superchip}`);
  assert.equal(byProfile.xochip, 19, `expected 19 xochip ROMs, got ${byProfile.xochip}`);

  const verify = runPython("pkgs/id/apps/chip8/scripts/import_chip8_archive.py", ["--verify"]);
  assert.equal(verify.status, 0, `import_chip8_archive.py --verify failed:\n${verify.combined}`);
});

// ---------------------------------------------------------------------------
// F8: Cartridge manifest vendorUrl / vendorRevision / licenseState
// ---------------------------------------------------------------------------
test("F8: cartridge-manifest schema & validator support commit-SHA vendorUrl and vendorRevision (oracle: F8 / Contract #2)", () => {
  const schema = readJson(repoPath("pkgs/id-explorer/platforms/cartridge-manifest.schema.json"));
  assert.ok(schema.properties?.vendorUrl, "schema must define optional vendorUrl");
  assert.ok(schema.properties?.vendorRevision, "schema must define optional vendorRevision");

  const sha = "1234567890abcdef1234567890abcdef12345678";
  const entry = sampleCartridgeManifest({
    vendorUrl: `https://github.com/developing-today-vendored/chip8Archive/blob/${sha}/roms/demo.ch8`,
    vendorRevision: sha,
    licenseState: "declared",
  });
  const res = validateCartridgeManifest(entry);
  assert.equal(res.ok, true, `validateCartridgeManifest rejected valid vendor fields: ${res.errors?.join("; ")}`);
  assert.equal(res.value.vendorRevision, sha);
  assert.equal(res.value.vendorUrl, entry.vendorUrl);
});

// ---------------------------------------------------------------------------
// F9: Commit-SHA source code directory links
// ---------------------------------------------------------------------------
test("F9: every packaged app carries 40-char sourceCommit and commit-pinned sourceUrl (never branch/tag) (oracle: F9 / Contract #1)", async (t) => {
  const packaged = readJson(repoPath("pkgs/id-explorer/src/packaged.json"));
  assert.ok(packaged.length >= 300);

  for (const app of packaged) {
    assert.ok(typeof app.sourcePath === "string" && app.sourcePath.length > 0, `${app.id}: missing sourcePath`);
    assert.match(String(app.sourceCommit ?? ""), SHA40_RE, `${app.id}: sourceCommit must be 40-char lowercase hex`);
    assert.ok(
      isCommitPinnedGitHubUrl(app.sourceUrl),
      `${app.id}: sourceUrl must be commit-SHA pinned GitHub URL, got '${app.sourceUrl}'`,
    );
    assert.ok(
      app.sourceUrl.includes(`/tree/${app.sourceCommit}/${app.sourcePath}`),
      `${app.id}: sourceUrl must match /tree/<sourceCommit>/<sourcePath>`,
    );
  }

  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/sub", "dev@example.org", "owner@example.org", "dev@example.org");
  const resp = await storeResponse(
    new Request("https://id.test/try/store/api"),
    db,
    actor,
    { fetch: () => new Response(null, { status: 404 }) },
  );
  assert.equal(resp.status, 200);
  const { listings } = await resp.json();
  const chip8 = listings.find((l) => l.id === "chip8");
  assert.ok(chip8, "chip8 must appear in Store API listings");
  assert.ok(isCommitPinnedGitHubUrl(chip8.sourceUrl), `Store API chip8.sourceUrl must be SHA-pinned, got ${chip8.sourceUrl}`);
});

// ---------------------------------------------------------------------------
// F10: Vendor URL rendered directly below True Source URL
// ---------------------------------------------------------------------------
test("F10: notices-panel renders vendorUrl directly below True Source URL in DOM order (oracle: F10 / Contract #1)", () => {
  const upstreamSha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const vendorSha = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const rawNotice = {
    systemId: "chip8",
    component: "CHIP-8 Archive",
    spdx: "CC0-1.0",
    attribution: "John Earnest & contributors",
    upstreamUrl: `https://github.com/JohnEarnest/chip8Archive/tree/${upstreamSha}`,
    revision: upstreamSha,
    vendorUrl: `https://github.com/developing-today-vendored/chip8Archive/tree/${vendorSha}`,
    vendorRevision: vendorSha,
  };

  const safe = extractSafeNoticeEntry(rawNotice);
  assert.ok(safe, "extractSafeNoticeEntry must succeed");
  assert.equal(safe.vendorUrl, rawNotice.vendorUrl, "extractSafeNoticeEntry must preserve vendorUrl");
  assert.equal(safe.vendorRevision, vendorSha, "extractSafeNoticeEntry must preserve vendorRevision");

  const { document } = createFakeDocument();
  const section = renderNoticesDom([safe], document);
  const links = section.querySelectorAll("a").map((a) => a.getAttribute("href"));
  const upstreamIdx = links.indexOf(rawNotice.upstreamUrl);
  const vendorIdx = links.indexOf(rawNotice.vendorUrl);
  assert.ok(upstreamIdx >= 0, "rendered DOM must contain upstreamUrl link");
  assert.ok(vendorIdx >= 0, "rendered DOM must contain vendorUrl link");
  assert.equal(vendorIdx, upstreamIdx + 1, "vendorUrl link must appear directly below/after True Source link");
  assert.equal(document.innerHTMLWrites, 0, "renderNoticesDom must not use innerHTML");
});

// ---------------------------------------------------------------------------
// F11: First-load notice for Super cabinets
// ---------------------------------------------------------------------------
test("F11: showSuperFirstLoadNotice renders full-screen overlay and skips immediately on keydown or pointerdown (oracle: F11 / Contract #3)", async () => {
  const mod = await dynamicImportRepo("pkgs/id-explorer/platforms/first-load-notice.mjs");
  assert.equal(typeof mod.showSuperFirstLoadNotice, "function");

  const { document } = createFakeDocument();
  const storage = createMemoryStorage();
  let doneCount = 0;
  const container = document.createElement("div");
  document.body.appendChild(container);

  const sourceUrl = "https://github.com/developing-today/code/tree/" + "a".repeat(40) + "/pkgs/id/apps/chip8";
  const vendorUrl = "https://github.com/developing-today-vendored/chip8Archive/tree/" + "b".repeat(40);
  mod.showSuperFirstLoadNotice({
    container,
    title: "CHIP-8 Cabinet",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC & contributors",
    copyright: "Copyright developing.today LLC",
    sourceUrl,
    vendorUrl,
    autoDismissMs: 5000,
    onDone: () => { doneCount += 1; },
    storage,
  });

  assert.ok(container.children.length > 0, "Super first-load overlay must mount into container");
  assert.match(container.textContent, /CHIP-8 Cabinet/);
  assert.match(container.textContent, /MIT OR Apache-2\.0/);
  const superLinks = container.querySelectorAll("a").map((a) => a.getAttribute("href"));
  const superSrcIdx = superLinks.indexOf(sourceUrl);
  const superVenIdx = superLinks.indexOf(vendorUrl);
  assert.ok(superSrcIdx >= 0, "Super notice must render sourceUrl link");
  assert.equal(superVenIdx, superSrcIdx + 1, "Super notice must render vendorUrl directly below sourceUrl");
  assert.equal(doneCount, 0, "onDone must not fire before dismissal");

  // Dispatch keydown to skip immediately
  container.dispatchEvent({ type: "keydown", key: " ", bubbles: true });
  assert.equal(doneCount, 1, "keydown must immediately skip Super notice and invoke onDone once");

  // Second run: pointerdown also skips immediately
  let done2 = 0;
  const container2 = document.createElement("div");
  document.body.appendChild(container2);
  mod.showSuperFirstLoadNotice({
    container: container2,
    title: "NES Cabinet",
    license: "MIT",
    author: "Test Author",
    copyright: "Copyright Test",
    autoDismissMs: 5000,
    onDone: () => { done2 += 1; },
    storage,
  });
  container2.dispatchEvent({ type: "pointerdown", bubbles: true });
  assert.equal(done2, 1, "pointerdown must immediately skip Super notice");

  // Third run: autoDismissMs auto-dismisses when no input fires
  let done3 = 0;
  const container3 = document.createElement("div");
  document.body.appendChild(container3);
  mod.showSuperFirstLoadNotice({
    container: container3,
    title: "Auto Dismiss Cabinet",
    license: "MIT",
    author: "Test Author",
    copyright: "Copyright Test",
    autoDismissMs: 25,
    onDone: () => { done3 += 1; },
    storage,
  });
  assert.equal(done3, 0, "autoDismissMs must not fire synchronously");
  await new Promise((resolve) => setTimeout(resolve, 90));
  assert.equal(done3, 1, "Super notice must auto-dismiss after autoDismissMs when no input fires");
  assert.equal(container3.children.length, 0, "auto-dismissed Super notice must remove overlay from DOM");
  assert.equal(document.innerHTMLWrites, 0, "first-load notice must not use innerHTML");
});

// ---------------------------------------------------------------------------
// F12: First-load notice for Website banner toast
// ---------------------------------------------------------------------------
test("F12: showWebNoticeToast renders dismissible banner toast with Dismiss, Don't show again, and Credits & Licenses (oracle: F12 / Contract #3)", async () => {
  const mod = await dynamicImportRepo("pkgs/id-explorer/platforms/first-load-notice.mjs");
  assert.equal(typeof mod.showWebNoticeToast, "function");

  const { document } = createFakeDocument();
  const storage = createMemoryStorage();
  const container = document.createElement("div");
  document.body.appendChild(container);
  let openedNotices = 0;
  const sourceUrl = "https://github.com/developing-today/code/tree/" + "a".repeat(40) + "/pkgs/id/apps/chip8";
  const vendorUrl = "https://github.com/developing-today-vendored/chip8Archive/tree/" + "b".repeat(40);

  mod.showWebNoticeToast({
    container,
    title: "Launchpad App",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC",
    copyright: "Copyright developing.today LLC",
    sourceUrl,
    vendorUrl,
    autoDismissMs: 10_000,
    onOpenNotices: () => { openedNotices += 1; },
    storage,
  });

  assert.ok(container.children.length > 0, "Web notice toast must mount");
  const text = container.textContent;
  assert.match(text, /Launchpad App/);
  assert.match(text, /MIT OR Apache-2\.0/);

  const toastLinks = container.querySelectorAll("a").map((a) => a.getAttribute("href"));
  const toastSrcIdx = toastLinks.indexOf(sourceUrl);
  const toastVenIdx = toastLinks.indexOf(vendorUrl);
  assert.ok(toastSrcIdx >= 0, "Web toast must render sourceUrl link");
  assert.equal(toastVenIdx, toastSrcIdx + 1, "Web toast must render vendorUrl directly below sourceUrl");

  const buttons = container.querySelectorAll("button");
  const creditsBtn = buttons.find((b) => /credits|license/i.test(b.textContent));
  assert.ok(creditsBtn, "toast must include a Credits & Licenses button");
  creditsBtn.click();
  assert.equal(openedNotices, 1, "clicking Credits & Licenses must invoke onOpenNotices");

  // Clicking "Dismiss" hides/removes toast WITHOUT persisting id.hideFirstLoadNotice=1
  const dismissBtn = buttons.find((b) => /dismiss|close/i.test(b.textContent));
  assert.ok(dismissBtn, "toast must include a Dismiss button");
  dismissBtn.click();
  assert.equal(container.children.length, 0, "clicking Dismiss must remove toast from container");
  assert.notEqual(
    storage.getItem("id.hideFirstLoadNotice"),
    "1",
    "clicking Dismiss must NOT persist id.hideFirstLoadNotice=1",
  );

  // Mount a fresh toast and click "Don't show again" -> persists id.hideFirstLoadNotice=1
  mod.showWebNoticeToast({
    container,
    title: "Launchpad App",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC",
    copyright: "Copyright developing.today LLC",
    sourceUrl,
    vendorUrl,
    autoDismissMs: 10_000,
    storage,
  });
  const dontShowBtn = container
    .querySelectorAll("button")
    .find((b) => /don'?t show|hide/i.test(b.textContent));
  assert.ok(dontShowBtn, "toast must include a 'Don't show again' control");
  dontShowBtn.click();
  assert.equal(storage.getItem("id.hideFirstLoadNotice"), "1", "Don't show again must persist id.hideFirstLoadNotice=1");
  assert.equal(document.innerHTMLWrites, 0, "Web toast must not use innerHTML");
});

// ---------------------------------------------------------------------------
// F13: User setting to hide first-load notice
// ---------------------------------------------------------------------------
test("F13: isFirstLoadNoticeHidden/setFirstLoadNoticeHidden persist localStorage['id.hideFirstLoadNotice'] across surfaces (oracle: F13 / Contract #3)", async () => {
  const mod = await dynamicImportRepo("pkgs/id-explorer/platforms/first-load-notice.mjs");
  const storage = createMemoryStorage();
  assert.equal(mod.isFirstLoadNoticeHidden(storage), false);

  mod.setFirstLoadNoticeHidden(true, storage);
  assert.equal(storage.getItem("id.hideFirstLoadNotice"), "1");
  assert.equal(mod.isFirstLoadNoticeHidden(storage), true);

  // When hidden, showSuperFirstLoadNotice immediately calls onDone without mounting overlay
  const { document } = createFakeDocument();
  const container = document.createElement("div");
  document.body.appendChild(container);
  let doneCalled = 0;
  mod.showSuperFirstLoadNotice({
    container,
    title: "Hidden Test",
    license: "MIT",
    author: "Test",
    copyright: "Test",
    onDone: () => { doneCalled += 1; },
    storage,
  });
  assert.equal(doneCalled, 1, "hidden Super notice must invoke onDone immediately");
  assert.equal(container.children.length, 0, "hidden Super notice must not mount overlay");

  mod.setFirstLoadNoticeHidden(false, storage);
  assert.equal(mod.isFirstLoadNoticeHidden(storage), false);

  // Verify all 4 UI surfaces wire up first-load-notice
  for (const rel of [
    "pkgs/id-explorer/super/main.mjs",
    "pkgs/id-explorer/player/player.mjs",
    "pkgs/id-explorer/store/store.mjs",
    "pkgs/id-explorer/system/system.mjs",
  ]) {
    const src = readText(repoPath(rel));
    assert.match(
      src,
      /first-load-notice|id\.hideFirstLoadNotice/,
      `${rel} must wire first-load-notice / id.hideFirstLoadNotice`,
    );
  }
});

// ---------------------------------------------------------------------------
// F14: Local cartridge upload in VMs
// ---------------------------------------------------------------------------
test("F14: /try/system/ exposes local cartridge file upload and SHA-256 save isolation (oracle: F14)", async () => {
  const html = readText(repoPath("pkgs/id-explorer/system/index.html"));
  assert.match(html, /<input[^>]+type=["']file["']/i, "system/index.html must include <input type='file'> for local cartridge upload");

  const sysSrc = readText(repoPath("pkgs/id-explorer/system/system.mjs"));
  assert.match(sysSrc, /FileReader|arrayBuffer\(\)|files\[0\]|drop/i, "system/system.mjs must handle local file upload / drop");

  const sysMod = await dynamicImportRepo("pkgs/id-explorer/system/system.mjs");
  assert.equal(typeof sysMod.resolveSaveLookupIdentity, "function");
  const digestA = "1".repeat(64);
  const digestB = "2".repeat(64);
  const idA = sysMod.resolveSaveLookupIdentity({
    activeSystem: { systemId: "chip8", profileId: "chip8" },
    activeCartDigest: digestA,
  });
  const idB = sysMod.resolveSaveLookupIdentity({
    activeSystem: { systemId: "chip8", profileId: "chip8" },
    activeCartDigest: digestB,
  });
  assert.equal(idA.systemId, "chip8", "resolveSaveLookupIdentity must return systemId");
  assert.equal(idA.profileId, "chip8", "resolveSaveLookupIdentity must return profileId");
  assert.equal(idA.sha256, digestA, "resolveSaveLookupIdentity must return digestA");
  assert.equal(idB.sha256, digestB, "resolveSaveLookupIdentity must return digestB");
  assert.notDeepEqual(idA, idB, "distinct uploaded ROM SHA-256 digests must resolve to isolated save identities");
});

// ---------------------------------------------------------------------------
// F15: Searchable published cartridge picker + "Go to App" button
// ---------------------------------------------------------------------------
test("F15: /try/system/ provides searchable published cartridge picker and 'Go to App' link to /try/store/?id= (oracle: F15)", async () => {
  const html = readText(repoPath("pkgs/id-explorer/system/index.html"));
  const js = readText(repoPath("pkgs/id-explorer/system/system.mjs"));
  const combined = `${html}\n${js}`;
  assert.match(combined, /Go to App/i, "/try/system/ must include a 'Go to App' control for published cartridges");
  assert.match(combined, /\/try\/store\/\?id=/, "'Go to App' link must target /try/store/?id=<id>");

  const sysMod = await dynamicImportRepo("pkgs/id-explorer/system/system.mjs");
  assert.equal(typeof sysMod.extractPublishedCartridgesFromStore, "function");
  assert.equal(typeof sysMod.mergeAndFilterCartridges, "function");

  const storePayload = {
    listings: [
      {
        id: "pub-star-hopper",
        kind: "cartridge",
        name: "Star Hopper",
        systemId: "chip8",
        profileId: "chip8",
        spdx: "CC0-1.0",
        cartridgeSha256: "a".repeat(64),
        description: "Published CHIP-8 space shooter",
      },
      {
        id: "pub-other-sys",
        kind: "cartridge",
        name: "Other System Cart",
        systemId: "nes",
        profileId: "nes",
        spdx: "MIT",
        cartridgeSha256: "b".repeat(64),
      },
      {
        id: "regular-app",
        kind: "app",
        name: "Regular App",
      },
    ],
  };

  const published = sysMod.extractPublishedCartridgesFromStore(storePayload, "chip8");
  assert.equal(published.length, 1, "extractPublishedCartridgesFromStore must filter to kind='cartridge' and matching systemId");
  assert.equal(published[0].appId, "pub-star-hopper");
  assert.equal(published[0].appUrl, "/try/store/?id=pub-star-hopper", "published cart must expose Go-to-App URL");

  const builtIn = [
    {
      cartridgeId: "chip8/blinky",
      slug: "blinky",
      systemId: "chip8",
      profileId: "chip8",
      title: "Blinky",
      description: "Built-in maze game",
      spdx: "CC0-1.0",
    },
  ];
  const mergedAll = sysMod.mergeAndFilterCartridges({ builtIn, published, query: "" });
  assert.equal(mergedAll.length, 2, "merged list must combine built-in and published cartridges");

  const filtered = sysMod.mergeAndFilterCartridges({ builtIn, published, query: "hopper" });
  assert.equal(filtered.length, 1, "search query must filter combined cartridge list");
  assert.equal(filtered[0].appId, "pub-star-hopper");
  assert.equal(filtered[0].isPublished, true);
  assert.equal(filtered[0].appUrl, "/try/store/?id=pub-star-hopper");
});

// ---------------------------------------------------------------------------
// F16: Live debugger & memory inspector while playing
// ---------------------------------------------------------------------------
test("F16: debugger-panel.mjs and adapter getDebugState()/readMemory() inspect live state with zero telemetry leakage (oracle: F16 / Contract #4)", async () => {
  const dbgMod = await dynamicImportRepo("pkgs/id-explorer/system/debugger-panel.mjs");
  assert.equal(typeof dbgMod.createDebuggerController, "function", "debugger-panel.mjs must export createDebuggerController");
  assert.equal(typeof dbgMod.renderDebuggerDom, "function", "debugger-panel.mjs must export renderDebuggerDom");
  assert.equal(typeof dbgMod.readAdapterDebugSnapshot, "function", "debugger-panel.mjs must export readAdapterDebugSnapshot");

  // Load a real fixture ROM into tic80 so memorySize > 0
  const ticMod = await dynamicImportRepo("pkgs/id-explorer/platforms/adapters/tic80.mjs");
  const adapter = instantiateAdapter(ticMod, "tic80");
  assert.equal(typeof adapter.getDebugState, "function", "adapter must implement getDebugState()");
  assert.equal(typeof adapter.readMemory, "function", "adapter must implement readMemory(offset, length)");

  const romBytes = fs.readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/tic80/beacon.tic"));
  await adapter.load(romBytes);
  adapter.runFrame();

  const snapshot = dbgMod.readAdapterDebugSnapshot(adapter, { offset: 0, length: 64 });
  assert.equal(snapshot.supported, true, "readAdapterDebugSnapshot must report supported=true");
  assert.ok(snapshot.memorySize > 0, `loaded tic80 must report memorySize > 0 (got ${snapshot.memorySize})`);
  assert.ok(snapshot.memoryBytes instanceof Uint8Array && snapshot.memoryBytes.length > 0);
  assert.ok(snapshot.debugState?.registers && typeof snapshot.debugState.registers === "object");

  const controller = dbgMod.createDebuggerController({ open: true, pageSize: 64 });
  const viewModel = controller.getViewModel(adapter, { running: true, systemName: "TIC-80" });
  const { document } = createFakeDocument();
  const panelEl = dbgMod.renderDebuggerDom(viewModel, document);
  assert.equal(document.innerHTMLWrites, 0, "renderDebuggerDom must never write innerHTML");
  assert.match(panelEl.textContent, /Live Debugger & Memory Inspector/);
  assert.match(panelEl.textContent, /0000:/, "debugger DOM must render hex memory dump rows");

  // Zero telemetry leakage check
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true, "adapter.getDiagnostics() must remain strictly privacy-safe");
  assert.equal(
    validateDiagnostics({ ...diag, registers: snapshot.debugState.registers }).ok,
    false,
    "validateDiagnostics must reject leaked register fields",
  );
  const renderedDiag = renderDiagnosticsText(buildDiagnosticSnapshot(diag));
  assert.doesNotMatch(renderedDiag, /registers|memoryDump|vramSnapshot/i, "diagnostics must never leak debugger state");
});

// ---------------------------------------------------------------------------
// F17: Publish cartridges same as apps
// ---------------------------------------------------------------------------
test("F17: storeResponse accepts kind='cartridge' publishing with systemId, SPDX, SHA pins, and /try/system/ launch URL (oracle: F17 / Contract #5)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/sub", "dev@example.org", "owner@example.org", "dev@example.org");
  const origin = "https://id.test";
  const rev = "c".repeat(40);
  const vendorRev = "d".repeat(40);
  const romBytes = Uint8Array.from([0x00, 0xe0, 0x60, 0x05, 0x12, 0x00]);
  const romSha256 = sha256Bytes(romBytes);
  const romBase64 = Buffer.from(romBytes).toString("base64");

  const listing = {
    kind: "cartridge",
    name: "E2E Blinky Cart",
    namespace: actor.id,
    description: "Published CHIP-8 cartridge for E2E verification.",
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    systemId: "chip8",
    profileId: "chip8",
    spdx: "CC0-1.0",
    licenseState: "declared",
    cartridgeSha256: romSha256,
    upstreamUrl: `https://github.com/example-org/carts/blob/${rev}/blinky.ch8`,
    upstreamRevision: rev,
    vendorUrl: `https://github.com/developing-today-vendored/carts/blob/${vendorRev}/blinky.ch8`,
    vendorRevision: vendorRev,
  };

  const pubResp = await storeResponse(
    new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: { origin, "content-type": "application/json" },
      body: JSON.stringify({ op: "publish", listing, filename: "blinky.ch8", base64: romBase64 }),
    }),
    db,
    actor,
    { fetch: () => new Response(null, { status: 404 }) },
  );
  assert.equal(pubResp.status, 200, `publish kind='cartridge' failed with status ${pubResp.status}`);
  const pubJson = await pubResp.json();
  assert.ok(pubJson.id, "published cartridge must receive an id");

  const listResp = await storeResponse(
    new Request(`${origin}/try/store/api`),
    db,
    actor,
    { fetch: () => new Response(null, { status: 404 }) },
  );
  const { listings } = await listResp.json();
  const saved = listings.find((x) => x.id === pubJson.id);
  assert.ok(saved, "published cartridge must appear in catalog listings");
  assert.equal(saved.kind, "cartridge");
  assert.equal(saved.systemId, "chip8");
  assert.equal(saved.cartridgeSha256, romSha256, "Store API must persist and return cartridgeSha256");
  assert.match(saved.launch ?? "", /^\/try\/system\/chip8\//, "cartridge launch URL must deep-link into /try/system/<systemId>/");

  const publishUi = readText(repoPath("pkgs/id-explorer/store/publish.mjs"));
  assert.match(publishUi, /cartridge/, "store/publish.mjs must expose cartridge publishing");
});

// ---------------------------------------------------------------------------
// F18: 5 new commercial-safe retro VMs (dos, snes, genesis, psx, n64)
// ---------------------------------------------------------------------------
test("F18: dos, snes, genesis, psx, and n64 are registered (total >= 25) with import-free WASM, notices, TOMLs, and Contract #3/#4 adapters (oracle: F18)", async () => {
  const allSystems = defaultRegistry.list();
  assert.ok(allSystems.length >= 25, `expected >= 25 registered systems, found ${allSystems.length}`);

  const NEGATIVE_WASM_RE = /^(?:bad-|oversized-|invalid-|start-section)/i;
  for (const sysId of NEW_RETRO_SYSTEMS) {
    const desc = defaultRegistry.get(sysId);
    assert.ok(desc, `system-registry.mjs must register '${sysId}'`);
    assert.equal(checkSpdxPolicy(desc.license.spdx).ok, true, `${sysId}: license SPDX must be commercial-safe`);

    // Required files
    const adapterRel = `pkgs/id-explorer/platforms/adapters/${sysId}.mjs`;
    const fixtureManifest = repoPath(`pkgs/id-explorer/platforms/fixtures/${sysId}/manifest.json`);
    const noticeJson = repoPath(`pkgs/id-explorer/platforms/notices/${sysId}.json`);
    const tomlPath = repoPath(`pkgs/id/platforms/fantasy-console/${sysId}.toml`);

    assert.ok(fileExists(repoPath(adapterRel)), `missing ${adapterRel}`);
    assert.ok(fileExists(fixtureManifest), `missing fixtures/${sysId}/manifest.json`);
    assert.ok(fileExists(noticeJson), `missing notices/${sysId}.json`);
    assert.ok(fileExists(tomlPath), `missing fantasy-console/${sysId}.toml`);

    // Every core / non-negative .wasm under fixtures/<sysId>/ must be strictly import-free
    const wasmFiles = listFilesRecursive(
      repoPath(`pkgs/id-explorer/platforms/fixtures/${sysId}`),
      (f) => f.endsWith(".wasm") && !NEGATIVE_WASM_RE.test(path.basename(f)),
    );
    assert.ok(wasmFiles.length > 0, `expected at least one core/non-negative .wasm under fixtures/${sysId}/`);
    for (const wf of wasmFiles) {
      const imports = inspectWasmImports(fs.readFileSync(wf));
      assert.equal(
        imports.length,
        0,
        `${path.relative(repoPath(), wf)} must be strictly import-free WASM (found ${imports.length} imports)`,
      );
    }

    // Adapter passes Contract #3 and exposes Contract #4 debug hooks
    const mod = await dynamicImportRepo(adapterRel);
    const adapter = instantiateAdapter(mod, sysId);
    assertAdapterContract(adapter);
    assert.equal(typeof adapter.getDebugState, "function", `${sysId}: missing getDebugState()`);
    assert.equal(typeof adapter.readMemory, "function", `${sysId}: missing readMemory()`);
  }
});

// ---------------------------------------------------------------------------
// F19: Child epics completion (4 remaining #23598 Roc games + STATUS.md)
// ---------------------------------------------------------------------------
test("F19: 4 remaining #23598 Roc games exist with valid app.toml and program/ dir, and STATUS.md references them (oracle: F19)", () => {
  const statusMd = readText(repoPath("doc/roc-arcade-program/STATUS.md"));
  for (const slug of CHILD_EPIC_GAMES) {
    const appDir = repoPath("pkgs/id/apps", slug);
    const tomlPath = path.join(appDir, "app.toml");
    const progDir = path.join(appDir, "program");
    assert.ok(fileExists(tomlPath), `missing ${slug}/app.toml`);
    assert.ok(fs.existsSync(progDir) && fs.statSync(progDir).isDirectory(), `missing ${slug}/program/ directory`);
    const toml = readText(tomlPath);
    assert.match(toml, new RegExp(`\\bid\\s*=\\s*"${slug}"`), `${slug}/app.toml must declare id = "${slug}"`);
    assert.ok(statusMd.includes(slug), `doc/roc-arcade-program/STATUS.md must reference ${slug}`);
  }
});
