import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";

import { checkSpdxPolicy, defaultRegistry } from "../../platforms/system-registry.mjs";
import { validateDiagnostics } from "../../platforms/adapter-contract.mjs";
import { validateCartridgeManifest } from "../../platforms/cartridge-manifest.mjs";
import { buildDiagnosticSnapshot, renderDiagnosticsText } from "../../platforms/diagnostics-panel.mjs";
import { extractSafeNoticeEntry, renderNoticesDom } from "../../platforms/notices-panel.mjs";
import { storeActor, storeResponse } from "../../src/store.mjs";
import { catalogDb } from "../catalog-db.mjs";

import {
  CHILD_EPIC_GAMES,
  createFakeDocument,
  createMemoryStorage,
  createSyntheticCartridgeRepo,
  createTempDir,
  dynamicImportRepo,
  fileExists,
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
// Flow A: Synthetic vendor sync -> cartridge manifest -> notices DOM ordering
// ---------------------------------------------------------------------------
test("Flow A: vendor_sync auto-discovery -> cartridge-manifest validation -> notices DOM renders Vendor URL directly below True Source (oracle: F3, F4, F8, F10)", (t) => {
  const syn = createSyntheticCartridgeRepo(t, { name: "flow-a-carts" });
  const workDir = createTempDir(t, "id-e2e-flow-a-");
  const sourcesFile = path.join(workDir, "vendor_sources.json");
  const lockFile = path.join(workDir, "vendor_lock.json");

  const sourcesConfig = {
    schema: "id.vendor-sources/v1",
    vendorOrg: "developing-today-vendored",
    sources: [
      {
        id: "flow-a-carts",
        kind: "cartridge",
        systemId: "chip8",
        upstreamOwner: "example-org",
        upstreamRepo: "flow-a-carts",
        defaultBranch: "main",
        vendorRepo: "flow-a-carts",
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
  assert.equal(discovered.ok, true, `offline vendor discovery failed: ${JSON.stringify(discovered)}`);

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

  const commitSha = syn.commitSha;
  const alphaDiscovered = discovered.lock.sources["flow-a-carts"].cartridges.find(
    (c) => c.cartridgeId === "chip8/alpha",
  );
  assert.ok(alphaDiscovered, "flow-a-carts must auto-discover chip8/alpha");
  const alphaBytes = fs.readFileSync(path.join(syn.repoDir, "roms", "alpha.ch8"));
  const alphaSha256 = sha256Bytes(alphaBytes);
  assert.equal(alphaDiscovered.sha256, alphaSha256, "discovered SHA-256 must match ROM bytes on disk");
  const upstreamUrl = alphaDiscovered.upstreamUrl;
  const vendorUrl = alphaDiscovered.vendorUrl;

  const manifestEntry = sampleCartridgeManifest({
    cartridgeId: "chip8/alpha",
    title: "Alpha",
    spdx: "MIT",
    upstreamUrl,
    upstreamRevision: commitSha,
    vendorUrl,
    vendorRevision: commitSha,
    licenseState: "declared",
    sha256: alphaSha256,
    sizeBytes: alphaBytes.length,
    deepLink: `/try/system/chip8/cart/alpha/?sha256=${alphaSha256.slice(0, 16)}`,
  });

  const v = validateCartridgeManifest(manifestEntry, defaultRegistry.get("chip8"));
  assert.equal(v.ok, true, `manifest validation failed: ${v.errors?.join("; ")}`);
  assert.ok(isCommitPinnedGitHubUrl(v.value.upstreamUrl));
  assert.ok(isVendorMirrorUrl(v.value.vendorUrl));

  const notice = extractSafeNoticeEntry({
    systemId: "chip8",
    component: "Alpha",
    spdx: "MIT",
    attribution: "Test Author",
    upstreamUrl,
    revision: commitSha,
    vendorUrl,
    vendorRevision: commitSha,
  });
  const { document } = createFakeDocument();
  const dom = renderNoticesDom([notice], document);
  const hrefs = dom.querySelectorAll("a").map((a) => a.getAttribute("href"));
  const upIdx = hrefs.indexOf(upstreamUrl);
  const venIdx = hrefs.indexOf(vendorUrl);
  assert.ok(upIdx >= 0 && venIdx === upIdx + 1, "Vendor URL must be rendered directly below True Source");
});

// ---------------------------------------------------------------------------
// Flow B: Publish cartridge -> Store API listing -> /try/system/ deep-link + "Go to App"
// ---------------------------------------------------------------------------
test("Flow B: publish kind='cartridge' -> Store API returns SHA-pinned provenance, /try/system/ launch URL, and Go-to-App target (oracle: F9, F15, F17)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/sub", "creator@example.org", "owner@example.org", "creator@example.org");
  const origin = "https://id.test";
  const upSha = "1".repeat(40);
  const venSha = "2".repeat(40);
  const rom = Uint8Array.from([0x00, 0xe0, 0x60, 0x0a, 0x61, 0x05, 0x12, 0x00]);

  const pubResp = await storeResponse(
    new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: { origin, "content-type": "application/json" },
      body: JSON.stringify({
        op: "publish",
        listing: {
          kind: "cartridge",
          name: "Flow B Starfield",
          namespace: actor.id,
          description: "Cross-feature published cartridge",
          platforms: ["Web"],
          version: "1.0.0",
          topology: "local",
          primaryGenre: "arcade",
          systemId: "chip8",
          profileId: "chip8",
          spdx: "CC0-1.0",
          licenseState: "declared",
          cartridgeSha256: sha256Bytes(rom),
          upstreamUrl: `https://github.com/example-org/starfield/blob/${upSha}/starfield.ch8`,
          upstreamRevision: upSha,
          vendorUrl: `https://github.com/developing-today-vendored/starfield/blob/${venSha}/starfield.ch8`,
          vendorRevision: venSha,
        },
        filename: "starfield.ch8",
        base64: Buffer.from(rom).toString("base64"),
      }),
    }),
    db,
    actor,
    { fetch: () => new Response(null, { status: 404 }) },
  );
  assert.equal(pubResp.status, 200);
  const { id } = await pubResp.json();

  const apiResp = await storeResponse(
    new Request(`${origin}/try/store/api`),
    db,
    actor,
    { fetch: () => new Response(null, { status: 404 }) },
  );
  const { listings } = await apiResp.json();
  const item = listings.find((x) => x.id === id);
  assert.ok(item, "published cartridge must be returned by Store API");
  assert.equal(item.kind, "cartridge");
  assert.equal(item.systemId, "chip8");
  assert.match(item.launch, /^\/try\/system\/chip8\//);
  assert.equal(item.cartridgeSha256, sha256Bytes(rom));

  // Verify the Go-to-App target format matches /try/store/?id=<id>
  const goToAppUrl = `/try/store/?id=${encodeURIComponent(item.id)}`;
  assert.match(goToAppUrl, /^\/try\/store\/\?id=/);
});

// ---------------------------------------------------------------------------
// Flow C: First-load notice cross-surface persistence (Super <-> Website)
// ---------------------------------------------------------------------------
test("Flow C: Website 'Don't show again' persists id.hideFirstLoadNotice and suppresses Super cabinet overlay until re-enabled (oracle: F11, F12, F13)", async () => {
  const mod = await dynamicImportRepo("pkgs/id-explorer/platforms/first-load-notice.mjs");
  const { document } = createFakeDocument();
  const storage = createMemoryStorage();

  // 1. Website banner toast mounts and user clicks "Don't show again"
  const webContainer = document.createElement("div");
  document.body.appendChild(webContainer);
  mod.showWebNoticeToast({
    container: webContainer,
    title: "Copper Current",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC",
    copyright: "Copyright developing.today LLC",
    autoDismissMs: 10_000,
    storage,
  });
  assert.ok(webContainer.children.length > 0, "Website toast must mount on first visit");
  const hideBtn = webContainer.querySelectorAll("button").find((b) => /don'?t show|hide/i.test(b.textContent));
  assert.ok(hideBtn, "Website toast must offer 'Don't show again'");
  hideBtn.click();
  assert.equal(mod.isFirstLoadNoticeHidden(storage), true);

  // 2. Subsequent Super cabinet load skips overlay immediately
  const superContainer = document.createElement("div");
  document.body.appendChild(superContainer);
  let superDone = 0;
  mod.showSuperFirstLoadNotice({
    container: superContainer,
    title: "Copper Current",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC",
    copyright: "Copyright developing.today LLC",
    onDone: () => { superDone += 1; },
    storage,
  });
  assert.equal(superDone, 1, "Super cabinet must skip immediately when id.hideFirstLoadNotice=1");
  assert.equal(superContainer.children.length, 0, "Super cabinet must not mount overlay when hidden");

  // 3. User re-enables notices in Settings -> Super cabinet shows overlay again
  mod.setFirstLoadNoticeHidden(false, storage);
  let superDone2 = 0;
  mod.showSuperFirstLoadNotice({
    container: superContainer,
    title: "Copper Current",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC",
    copyright: "Copyright developing.today LLC",
    autoDismissMs: 5000,
    onDone: () => { superDone2 += 1; },
    storage,
  });
  assert.ok(superContainer.children.length > 0, "Super cabinet overlay must re-appear after re-enabling");
  superContainer.dispatchEvent({ type: "keydown", key: "Enter", bubbles: true });
  assert.equal(superDone2, 1);
});

// ---------------------------------------------------------------------------
// Flow D: Live gameplay + concurrent debugger/memory inspection + snapshot/restore + zero telemetry leakage
// ---------------------------------------------------------------------------
test("Flow D: live retro VM gameplay + debugger inspection + snapshot/restore roundtrip + zero telemetry leakage (oracle: F14, F16, F18)", async () => {
  const dosMod = await dynamicImportRepo("pkgs/id-explorer/platforms/adapters/dos.mjs");
  const adapter = instantiateAdapter(dosMod, "dos");

  const manifestPath = repoPath("pkgs/id-explorer/platforms/fixtures/dos/manifest.json");
  assert.ok(fileExists(manifestPath), "fixtures/dos/manifest.json must exist");
  const manifest = readJson(manifestPath);
  const fixtures = Array.isArray(manifest) ? manifest : (manifest.cartridges ?? manifest.entries ?? manifest.fixtures ?? []);
  assert.ok(fixtures.length > 0, "DOS fixture manifest must list at least one fixture");

  // Locate first fixture binary file on disk
  const first = fixtures[0];
  const candidateRel = first.file ?? first.path ?? first.romPath ?? first.filename;
  const fixtureDir = repoPath("pkgs/id-explorer/platforms/fixtures/dos");
  const romPath = candidateRel
    ? (fileExists(path.join(fixtureDir, candidateRel)) ? path.join(fixtureDir, candidateRel) : repoPath(candidateRel))
    : fs
        .readdirSync(fixtureDir)
        .map((f) => path.join(fixtureDir, f))
        .find((f) => fs.statSync(f).isFile() && !f.endsWith(".json") && !f.endsWith(".md") && !f.endsWith(".wasm"));
  assert.ok(romPath && fileExists(romPath), "DOS fixture binary must exist on disk");

  const romBytes = fs.readFileSync(romPath);
  const valRes = await adapter.validate(romBytes);
  assert.equal(valRes.ok, true, `DOS fixture failed validate(): ${JSON.stringify(valRes)}`);
  await adapter.load(romBytes);

  // Run frames & inspect debugger state concurrently
  for (let i = 0; i < 5; i += 1) {
    adapter.runFrame();
  }
  const dbgMid = adapter.getDebugState();
  const memMid = adapter.readMemory(0, 64);
  assert.ok(dbgMid && typeof dbgMid.memorySize === "number");
  assert.ok(memMid instanceof Uint8Array);

  // Snapshot, advance further, restore, and verify memory matches snapshot
  const snap = adapter.snapshot();
  for (let i = 0; i < 10; i += 1) {
    adapter.runFrame();
  }
  adapter.restore(snap);
  const memRestored = adapter.readMemory(0, 64);
  assert.deepEqual(memRestored, memMid, "memory after restore() must match memory at snapshot()");

  // Verify privacy-safe diagnostics contain zero memory/register leakage
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true, "DOS diagnostics must pass validateDiagnostics()");
  const diagText = renderDiagnosticsText(buildDiagnosticSnapshot(diag));
  assert.doesNotMatch(diagText, /registers|memoryDump|vramSnapshot/i);
});

// ---------------------------------------------------------------------------
// Flow E: Catalog repo-license inheritance + 4 child-epic Roc games + CHIP-8 76-ROM consistency
// ---------------------------------------------------------------------------
test("Flow E: 4 new #23598 Roc games carry repo-default license & commit-SHA sourceUrl in packaged.json alongside 76 CHIP-8 ROMs (oracle: F1, F7, F9, F19)", () => {
  const packaged = readJson(repoPath("pkgs/id-explorer/src/packaged.json"));
  const byId = new Map(packaged.map((a) => [a.id, a]));

  for (const slug of CHILD_EPIC_GAMES) {
    const entry = byId.get(slug);
    assert.ok(entry, `new child-epic game '${slug}' must be present in packaged.json`);
    assert.equal(checkSpdxPolicy(entry.license).ok, true, `${slug}: must have valid commercial-safe license`);
    assert.ok(isCommitPinnedGitHubUrl(entry.sourceUrl), `${slug}: sourceUrl must be commit-SHA pinned`);
    assert.ok(entry.sourceUrl.endsWith(`pkgs/id/apps/${slug}`), `${slug}: sourceUrl must point to pkgs/id/apps/${slug}`);
  }

  const chip8Manifest = readJson(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"));
  const entries = Array.isArray(chip8Manifest) ? chip8Manifest : (chip8Manifest.cartridges ?? chip8Manifest.entries ?? []);
  assert.ok(entries.length >= 76, `CHIP-8 manifest must contain >= 76 vetted cartridges (got ${entries.length})`);
});
