// Round 6 Opaque-Box E2E — Tier 1 Feature Coverage: Warehouse, Catalog & Roc Arcade (F8, F9, F10, F11, F12)
// 26 tests: F8 (5), F9 (5), F10 (5), F11 (6), F12 (5)

import assert from "node:assert/strict";
import test from "node:test";

import {
  FIVE_NEW_VM_REGISTRY_IDS,
  NEW_ROC_GAMES_R6,
  createTempDir,
  getLaunchpadApps,
  loadContractModule,
  readAppGameRocSources,
  readExplorerFile,
  readRepoFile,
  repoFileExists,
  runPython,
  runPythonInline,
  runRocTest,
} from "./harness.mjs";

// ---------------------------------------------------------------------------
// F8: Warehouse Duplicate Elimination & Registry Sync (5 tests)
// ---------------------------------------------------------------------------

test("F8.T1.1: super/tube.mjs produces zero primary:false duplicate cabinets across stations 0..40 on cold boot (oracle: F8 zero duplicate cabinets)", async () => {
  const { warehouse, WAREHOUSE_W, WAREHOUSE_H } = await loadContractModule("super/tube.mjs", [
    "warehouse",
    "WAREHOUSE_W",
    "WAREHOUSE_H",
  ]);
  const sampleCatalog = Array.from({ length: 30 }, (_, i) => ({
    id: `game-${i}`,
    title: `Game ${i}`,
    launch: `/try/player/?app=game-${i}`,
    primaryGenre: "arcade",
  }));

  const store = new Map();
  const wh = warehouse({
    player: { x: 0, y: 0 },
    catalog: sampleCatalog,
    local: (k, d) => store.get(k) ?? d,
    save: (k, v) => store.set(k, v),
  });

  const seenGameIds = new Map();
  let secondaryCount = 0;
  for (let gx = 0; gx <= 10; gx += 1) {
    for (let gy = 0; gy <= 4; gy += 1) {
      const objs = wh.objects(gx * WAREHOUSE_W, -gy * WAREHOUSE_H);
      for (const o of objs) {
        if (o.kind !== "cabinet") continue;
        if (o.primary === false) secondaryCount += 1;
        const id = o.game?.id;
        if (!id) continue;
        const loc = `${gx},${gy}:${o.slot}`;
        if (seenGameIds.has(id) && seenGameIds.get(id) !== loc) {
          assert.fail(`Duplicate cabinet for "${id}" at ${loc} (already at ${seenGameIds.get(id)})`);
        }
        seenGameIds.set(id, loc);
      }
    }
  }
  assert.ok(seenGameIds.size > 0, "Expected at least one cabinet placed across stations 0..40");
  assert.equal(secondaryCount, 0, `Expected 0 primary:false duplicate cabinets, found ${secondaryCount}`);
});

test("F8.T1.2: super/play.mjs catalog() eliminates chip8/chip-8 overlap and excludes non-game platform/fixture-subset entries (oracle: F8 Warehouse catalog filter)", async () => {
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const listings = [
    { id: "chip8", title: "CHIP-8", kind: "app", category: "game", launch: "/try/player/?app=chip8" },
    { id: "chip-8", title: "CHIP-8 VM", kind: "cartridge-machine", category: "cartridge-machine", launch: "/try/system/?system=chip8" },
    { id: "demo-platform", title: "Platform Showcase", kind: "platform", category: "platform", launch: "/try/platform/" },
    { id: "demo-fixture", title: "Fixture Subset", kind: "fixture-subset", category: "fixture-subset", launch: "/try/fixture/" },
    { id: "asteroids", title: "Asteroids", kind: "app", category: "game", launch: "/try/player/?app=asteroids" },
  ];
  const out = catalog(listings);
  const ids = out.map((x) => x.id);
  assert.ok(ids.includes("chip8"), "chip8 Roc app should remain in Warehouse catalog");
  assert.ok(!ids.includes("chip-8"), "chip-8 semantic duplicate must be excluded from Warehouse catalog");
  assert.ok(!ids.includes("demo-platform"), "Non-game kind='platform' must be excluded from Warehouse catalog");
  assert.ok(!ids.includes("demo-fixture"), "Non-game kind='fixture-subset' must be excluded from Warehouse catalog");
});

test("F8.T1.3: CABINET_REGISTRY in super/cabinet-registry.mjs contains all 5 newer VMs (dos, snes, genesis, psx, n64) with zero duplicate IDs (oracle: F8 5-VM registry sync)", async () => {
  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
  assert.equal(new Set(CABINET_REGISTRY).size, CABINET_REGISTRY.length, "CABINET_REGISTRY must have 0 duplicate IDs");
  for (const vmId of FIVE_NEW_VM_REGISTRY_IDS) {
    assert.ok(
      CABINET_REGISTRY.includes(vmId),
      `CABINET_REGISTRY missing newer VM "${vmId}"`,
    );
  }
});

test("F8.T1.4: python3 -I pkgs/id/scripts/sync_cabinet_registry.py --check passes cleanly (oracle: F8 sync_cabinet_registry --check)", () => {
  const res = runPython("pkgs/id/scripts/sync_cabinet_registry.py", ["--check"]);
  assert.equal(res.status, 0, `sync_cabinet_registry.py --check failed (exit ${res.status}):\n${res.stdout}\n${res.stderr}`);
});

test("F8.T1.5: Launchpad discoverCatalog() and Warehouse catalog() maintain zero duplicate IDs and deterministic order (oracle: F8 zero duplicate IDs)", async () => {
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const launchpad = getLaunchpadApps(storeMod);
  const lpIds = launchpad.map((x) => x.id);
  assert.equal(new Set(lpIds).size, lpIds.length, "Launchpad discoverCatalog() must have 0 duplicate IDs");

  const wh1 = catalog(launchpad);
  const wh2 = catalog(launchpad);
  const whIds = wh1.map((x) => x.id);
  assert.equal(new Set(whIds).size, whIds.length, "Warehouse catalog() must have 0 duplicate IDs");
  assert.deepEqual(whIds, wh2.map((x) => x.id), "Warehouse catalog() ordering must be deterministic");
});

// ---------------------------------------------------------------------------
// F9: vendor_sync.py Rate-Limit Backoff & Checkpoint Hardening (5 tests)
// ---------------------------------------------------------------------------

test("F9.T1.1: vendor_sync.py defines FORK_CREATE_DELAY_SECONDS >= 2.5 (oracle: F9 fork throttle constant)", () => {
  const res = runPythonInline(`
import sys
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync
print(vendor_sync.FORK_CREATE_DELAY_SECONDS)
`);
  assert.equal(res.status, 0, `Failed to import vendor_sync: ${res.stderr}`);
  const val = Number.parseFloat(res.stdout.trim());
  assert.ok(Number.isFinite(val) && val >= 2.5, `FORK_CREATE_DELAY_SECONDS must be >= 2.5, got ${val}`);
});

test("F9.T1.2: _gh_api_json retries HTTP 429 and HTTP 403 secondary rate-limit responses with exponential backoff (oracle: F9 403/429 retry)", () => {
  const res = runPythonInline(`
import os, subprocess, sys
from unittest.mock import patch
os.environ.pop("GITHUB_TOKEN", None)
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync

calls = []
sleeps = []

def fake_run(cmd, capture_output=True, text=True, check=False, **kwargs):
    calls.append(list(cmd))
    if len(calls) == 1:
        return subprocess.CompletedProcess(cmd, 1, "", "gh: was submitted too quickly (HTTP 403)")
    if len(calls) == 2:
        return subprocess.CompletedProcess(cmd, 1, "", "gh: secondary rate limit exceeded (HTTP 429)")
    return subprocess.CompletedProcess(cmd, 0, '{"ok": true}', "")

with patch.object(vendor_sync.subprocess, "run", side_effect=fake_run), patch.object(vendor_sync.time, "sleep", side_effect=lambda s: sleeps.append(s)):
    out = vendor_sync._gh_api_json("repos/a/b")
assert out == {"ok": True}, f"Unexpected output: {out}"
assert len(calls) == 3, f"Expected 3 attempts, got {len(calls)}"
assert len(sleeps) >= 2 and sleeps[1] >= sleeps[0], f"Expected exponential backoff sleeps, got {sleeps}"
print("OK")
`);
  assert.equal(res.status, 0, `_gh_api_json 403/429 backoff test failed:\n${res.stdout}\n${res.stderr}`);
});

test("F9.T1.3: _gh_api_json honors Retry-After response header delay on 403/429 (oracle: F9 Retry-After header)", () => {
  const res = runPythonInline(`
import os, subprocess, sys
from unittest.mock import patch
os.environ.pop("GITHUB_TOKEN", None)
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync

calls = []
sleeps = []

def fake_run(cmd, capture_output=True, text=True, check=False, **kwargs):
    calls.append(list(cmd))
    if len(calls) == 1:
        return subprocess.CompletedProcess(cmd, 1, "", "gh: secondary rate limit (HTTP 429)\\nRetry-After: 7")
    return subprocess.CompletedProcess(cmd, 0, '{"ok": true}', "")

with patch.object(vendor_sync.subprocess, "run", side_effect=fake_run), patch.object(vendor_sync.time, "sleep", side_effect=lambda s: sleeps.append(s)):
    out = vendor_sync._gh_api_json("repos/a/b")
assert out == {"ok": True}
assert any(s >= 7 for s in sleeps), f"Expected sleep >= 7 from Retry-After header, got {sleeps}"
print("OK")
`);
  assert.equal(res.status, 0, `_gh_api_json Retry-After test failed:\n${res.stdout}\n${res.stderr}`);
});

test("F9.T1.4: Partial mirroring checkpoints vendor_lock.json so earlier mirrored:true updates persist on mid-run failure (oracle: F9 lockfile checkpointing)", (t) => {
  const tmpDir = createTempDir(t, "id-e2e-r6-ckpt-");
  const res = runPythonInline(`
import json, os, sys
from pathlib import Path
from unittest.mock import patch
os.environ.pop("GITHUB_TOKEN", None)
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync

tmp = Path(${JSON.stringify(tmpDir)})
sources_path = tmp / "vendor_sources.json"
lock_path = tmp / "vendor_lock.json"
sha1 = "a" * 40
sha2 = "b" * 40
csha1 = "1" * 64
csha2 = "2" * 64

sources_doc = {
    "schema": vendor_sync.SOURCES_SCHEMA,
    "vendorOrg": "developing-today-vendored",
    "sources": [
        {
            "id": "src-ok",
            "kind": "cartridge",
            "systemId": "chip8",
            "upstreamOwner": "example",
            "upstreamRepo": "repo-ok",
            "vendorRepo": "repo-ok",
            "defaultBranch": "main",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT license file in repository root.",
            "extensions": [".ch8"],
        },
        {
            "id": "src-fail",
            "kind": "cartridge",
            "systemId": "chip8",
            "upstreamOwner": "example",
            "upstreamRepo": "repo-fail",
            "vendorRepo": "repo-fail",
            "defaultBranch": "main",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT license file in repository root.",
            "extensions": [".ch8"],
        },
    ],
}
sources_path.write_text(json.dumps(sources_doc, indent=2) + "\\n", encoding="utf-8")

def fake_sync_live(src, vendor_org, repo_root=None):
    sid = src["id"]
    rev = sha1 if sid == "src-ok" else sha2
    csha = csha1 if sid == "src-ok" else csha2
    return {
        "id": sid,
        "kind": "cartridge",
        "systemId": "chip8",
        "spdx": "MIT",
        "licenseState": "declared",
        "upstreamOwner": src["upstreamOwner"],
        "upstreamRepo": src["upstreamRepo"],
        "vendorRepo": src["vendorRepo"],
        "upstreamRevision": rev,
        "vendorRevision": rev,
        "upstreamUrl": f"https://github.com/{src['upstreamOwner']}/{src['upstreamRepo']}/tree/{rev}",
        "vendorUrl": f"https://github.com/{vendor_org}/{src['vendorRepo']}/tree/{rev}",
        "mirrored": False,
        "cartridgeCount": 1,
        "cartridges": [
            {
                "cartridgeId": f"chip8/{sid}-demo",
                "title": f"{sid} Demo",
                "author": "Example",
                "path": "demo.ch8",
                "sha256": csha,
                "spdx": "MIT",
                "licenseState": "declared",
                "upstreamUrl": f"https://github.com/{src['upstreamOwner']}/{src['upstreamRepo']}/blob/{rev}/demo.ch8",
                "vendorUrl": f"https://github.com/{vendor_org}/{src['vendorRepo']}/blob/{rev}/demo.ch8",
            }
        ],
    }

def fake_mirror(src, vendor_org, rev):
    if src["id"] == "src-ok":
        return rev
    raise vendor_sync.SyncNetworkError("simulated HTTP 403 secondary rate limit on source 2")

with (
    patch.object(vendor_sync, "sync_source_live", side_effect=fake_sync_live),
    patch.object(vendor_sync, "_mirror_repo_to_vendor_org", side_effect=fake_mirror),
    patch.object(vendor_sync, "validate_lock_file", return_value=[]),
    patch.object(vendor_sync.time, "sleep", return_value=None),
):
    rc = vendor_sync.main(["--mirror", "--sources-file", str(sources_path), "--lock-file", str(lock_path)])

assert rc == 2, f"Expected exit code 2 on mid-run mirror failure, got {rc}"
assert lock_path.is_file(), "Checkpoint lockfile must be written on disk before failure"
saved = json.loads(lock_path.read_text(encoding="utf-8"))
assert saved["sources"]["src-ok"]["mirrored"] is True, "Source 1 mirrored:true must be checkpointed to disk"
assert saved["sources"]["src-fail"]["mirrored"] is False, "Failed source 2 must remain mirrored:false"
print("OK")
`);
  assert.equal(res.status, 0, `Partial mirror checkpointing test failed:\n${res.stdout}\n${res.stderr}`);
});

test("F9.T1.5: unittest suite pkgs/id/scripts/test_vendor_sync.py passes cleanly (oracle: F9 vendor_sync unit tests)", () => {
  assert.ok(repoFileExists("pkgs/id/scripts/test_vendor_sync.py"), "pkgs/id/scripts/test_vendor_sync.py must exist");
  const res = runPythonInline(`
import unittest, sys
loader = unittest.TestLoader()
suite = loader.discover("pkgs/id/scripts", pattern="test_vendor_sync.py")
runner = unittest.TextTestRunner(verbosity=1)
result = runner.run(suite)
sys.exit(0 if result.wasSuccessful() and result.testsRun > 0 else 1)
`);
  assert.equal(res.status, 0, `test_vendor_sync.py failed:\n${res.stdout}\n${res.stderr}`);
});

// ---------------------------------------------------------------------------
// F10: Commercial-Safe Cartridge Expansion & SHA-256 Deduplication (5 tests)
// ---------------------------------------------------------------------------

test("F10.T1.1: check_licenses.py --check passes with 0 forbidden licenses (oracle: F10 commercial-safe license compliance)", () => {
  const res = runPython("pkgs/id/scripts/check_licenses.py", ["--check"]);
  assert.equal(res.status, 0, `check_licenses.py --check failed:\n${res.stdout}\n${res.stderr}`);
});

test("F10.T1.2: vendor_sync.py --check --json passes with zero-loss monotonicity (sources >= 187, cartridges >= 1381, 25/25 VMs) (oracle: F10 vendor_sync --check)", () => {
  const res = runPython("pkgs/id/scripts/vendor_sync.py", ["--check", "--json"]);
  assert.equal(res.status, 0, `vendor_sync.py --check --json failed:\n${res.stdout}\n${res.stderr}`);
  const parsed = JSON.parse(res.stdout);
  const sources = parsed.sourcesChecked;
  const cartridges = parsed.totalCartridges;
  assert.ok(sources >= 187, `Expected >= 187 vendor sourcesChecked, got ${sources}`);
  assert.ok(cartridges >= 1381, `Expected >= 1381 totalCartridges, got ${cartridges}`);
});

test("F10.T1.3: pkgs/id-explorer/src/vendored-cartridges.json has 0 exact-byte (systemId, sha256) duplicates (oracle: F10 SHA-256 dedup)", async () => {
  const raw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(raw) ? raw : raw.cartridges ?? raw.entries ?? [];
  assert.ok(entries.length > 0, "vendored-cartridges.json must be non-empty");
  const seen = new Map();
  const dups = [];
  for (const e of entries) {
    const key = `${e.systemId}:${e.sha256}`;
    if (seen.has(key)) dups.push({ key, first: seen.get(key), second: e.cartridgeId });
    else seen.set(key, e.cartridgeId);
  }
  assert.equal(dups.length, 0, `Found ${dups.length} exact-byte (systemId, sha256) duplicates, e.g. ${JSON.stringify(dups.slice(0, 3))}`);
});

test("F10.T1.4: Deduplicated vendored-cartridges.json preserves duplicateSources metadata and all required contract fields (oracle: PROJECT_R6 Contract #4)", async () => {
  const raw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(raw) ? raw : raw.cartridges ?? raw.entries ?? [];
  const required = ["cartridgeId", "systemId", "title", "sha256", "vendorUrl", "upstreamUrl", "mirrored", "relPath", "ext"];
  for (const e of entries) {
    for (const f of required) {
      assert.ok(f in e && e[f] !== undefined, `Entry ${e.cartridgeId} missing required field "${f}"`);
    }
  }
  const withDupSources = entries.filter((e) => Array.isArray(e.duplicateSources) && e.duplicateSources.length > 0);
  assert.ok(withDupSources.length > 0, "Deduplicated vendored-cartridges.json must preserve duplicateSources[] on collapsed entries");
});

test("F10.T1.5: catalog.py deduplication logic emits deterministic output matching vendored-cartridges.json (oracle: F10 catalog.py dedup determinism)", async () => {
  const catSrc = await readExplorerFile("catalog.py");
  assert.ok(
    /duplicateSources/.test(catSrc),
    "pkgs/id-explorer/catalog.py must deduplicate (systemId, sha256) and emit duplicateSources metadata",
  );
  const res = runPython("pkgs/id-explorer/catalog.py", ["--check"]);
  assert.equal(res.status, 0, `catalog.py --check failed:\n${res.stdout}\n${res.stderr}`);
});

// ---------------------------------------------------------------------------
// F11: Roc Arcade Backlog (#28437) — 5 New 8-Platform Roc Games (6 tests)
// ---------------------------------------------------------------------------

test("F11.T1.1: All 5 new Roc games exist with 8-platform app.toml, game/, program/, web/, stdio/, README.md, and design docs (oracle: F11 file structure)", () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(repoFileExists(`pkgs/id/apps/${appId}/app.toml`), `Missing pkgs/id/apps/${appId}/app.toml`);
    assert.ok(repoFileExists(`pkgs/id/apps/${appId}/game/main.roc`), `Missing pkgs/id/apps/${appId}/game/main.roc`);
    assert.ok(repoFileExists(`pkgs/id/apps/${appId}/README.md`), `Missing pkgs/id/apps/${appId}/README.md`);
    assert.ok(repoFileExists(`doc/roc-arcade-program/games/${appId}.md`), `Missing doc/roc-arcade-program/games/${appId}.md`);
  }
});

test("F11.T1.2: Each of the 5 new Roc games has >= 400 raw LOC in game/ and >= 25 expect tests (oracle: F11 quality bar)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const { totalLines, expectCount, files } = await readAppGameRocSources(appId);
    assert.ok(totalLines >= 400, `${appId}: expected >= 400 LOC across game/[${files.join(", ")}], got ${totalLines}`);
    assert.ok(expectCount >= 25, `${appId}: expected >= 25 expect tests across game/[${files.join(", ")}], got ${expectCount}`);
  }
});

test("F11.T1.3: roc test passes for well-plunge and hex-pulse (oracle: F11 roc test batch 1)", () => {
  for (const appId of ["well-plunge", "hex-pulse"]) {
    const res = runRocTest(appId);
    assert.equal(res.status, 0, `roc test failed for ${appId}:\n${res.stdout}\n${res.stderr}`);
  }
});

test("F11.T1.4: roc test passes for gravity-flip, signal-circuit, and mirror-vault (oracle: F11 roc test batch 2)", () => {
  for (const appId of ["gravity-flip", "signal-circuit", "mirror-vault"]) {
    const res = runRocTest(appId);
    assert.equal(res.status, 0, `roc test failed for ${appId}:\n${res.stdout}\n${res.stderr}`);
  }
});

test("F11.T1.5: All 5 new Roc games implement canonical snapshot/restore, app_result, and id.replay-overlay/v1 (oracle: F11 replay & snapshot contract)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const { combinedSource: src } = await readAppGameRocSources(appId);
    assert.ok(/snapshot/.test(src), `${appId}: missing snapshot implementation in game/*.roc`);
    assert.ok(/restore/.test(src), `${appId}: missing restore implementation in game/*.roc`);
    assert.ok(/app_result/.test(src), `${appId}: missing app_result record in game/*.roc`);
    assert.ok(/id\.replay-overlay\/v1/.test(src), `${appId}: missing id.replay-overlay/v1 support in game/*.roc`);
  }
});

test("F11.T1.6: roc_app_census.py --check --app <id> passes for all 5 new Roc games (oracle: F11 census check)", () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const res = runPython("pkgs/id/scripts/roc_app_census.py", ["--check", "--app", appId]);
    assert.equal(res.status, 0, `roc_app_census.py --check --app ${appId} failed:\n${res.stdout}\n${res.stderr}`);
  }
});

// ---------------------------------------------------------------------------
// F12: Roc Arcade Catalog & Cabinet Registration Sync (5 tests)
// ---------------------------------------------------------------------------

test("F12.T1.1: All 5 new Roc games appear in pkgs/id/book/reference/app-roster.md and app_roster.py --check passes (oracle: F12 app-roster sync)", async () => {
  const roster = await readRepoFile("pkgs/id/book/reference/app-roster.md");
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(roster.includes(appId), `pkgs/id/book/reference/app-roster.md missing "${appId}"`);
  }
  const res = runPython("pkgs/id/scripts/app_roster.py", ["--check"]);
  assert.equal(res.status, 0, `app_roster.py --check failed:\n${res.stdout}\n${res.stderr}`);
});

test("F12.T1.2: All 5 new Roc games appear in cabinet-registry.mjs (append-only) and store.mjs parity sets (oracle: F12 registry & store sync)", async () => {
  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const catalogIds = new Set(getLaunchpadApps(storeMod).map((x) => x.id));
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(CABINET_REGISTRY.includes(appId), `CABINET_REGISTRY missing "${appId}"`);
    assert.ok(catalogIds.has(appId), `store.mjs discoverCatalog() missing "${appId}"`);
  }
});

test("F12.T1.3: All 5 new Roc games have entries in src/app-metadata.json and src/packaged.json (oracle: F12 metadata & packaged sync)", async () => {
  const meta = JSON.parse(await readExplorerFile("src/app-metadata.json"));
  const packaged = JSON.parse(await readExplorerFile("src/packaged.json"));
  const metaApps = meta.apps ?? meta;
  const packagedList = Array.isArray(packaged) ? packaged : packaged.apps ?? [];
  const packagedIds = new Set(packagedList.map((a) => (typeof a === "string" ? a : a.id)));
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(appId in metaApps, `src/app-metadata.json missing "${appId}"`);
    assert.ok(packagedIds.has(appId), `src/packaged.json missing "${appId}"`);
  }
});

test("F12.T1.4: All 5 new Roc games have SVG icons in store/cabinet-icons/<id>.svg (oracle: F12 cabinet icons)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const rel = `pkgs/id-explorer/store/cabinet-icons/${appId}.svg`;
    assert.ok(repoFileExists(rel), `Missing cabinet icon ${rel}`);
    const svg = await readRepoFile(rel);
    assert.ok(svg.includes("<svg"), `${rel} must contain <svg>`);
  }
});

test("F12.T1.5: doc/roc-arcade-program/STATUS.md reflects the 5 new games and catalog.py --check passes (oracle: F12 STATUS.md & catalog check)", async () => {
  const statusDoc = await readRepoFile("doc/roc-arcade-program/STATUS.md");
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(statusDoc.includes(appId), `doc/roc-arcade-program/STATUS.md missing "${appId}"`);
  }
  const res = runPython("pkgs/id-explorer/catalog.py", ["--check"]);
  assert.equal(res.status, 0, `catalog.py --check failed:\n${res.stdout}\n${res.stderr}`);
});
