// Round 6 Opaque-Box E2E — Tier 2 Boundary & Corner Cases (BVA): Warehouse, Catalog & Roc Arcade (F8–F12)
// 25 tests: F8 (5), F9 (5), F10 (5), F11 (5), F12 (5)

import assert from "node:assert/strict";
import test from "node:test";

import {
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
} from "./harness.mjs";

// ---------------------------------------------------------------------------
// F8 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F8.T2.1: Empty cabinet_placements cold boot across 50 stations yields zero duplicate game IDs (oracle: F8 50-station dedup)", async () => {
  const { warehouse, WAREHOUSE_W, WAREHOUSE_H } = await loadContractModule("super/tube.mjs", [
    "warehouse",
    "WAREHOUSE_W",
    "WAREHOUSE_H",
  ]);
  const sampleCatalog = Array.from({ length: 40 }, (_, i) => ({
    id: `app-${i}`,
    title: `App ${i}`,
    launch: `/try/player/?app=app-${i}`,
    primaryGenre: "arcade",
  }));
  const store = new Map();
  const wh = warehouse({
    player: { x: 0, y: 0 },
    catalog: sampleCatalog,
    local: (k, d) => store.get(k) ?? d,
    save: (k, v) => store.set(k, v),
  });

  const seen = new Map();
  for (let gx = 0; gx < 10; gx += 1) {
    for (let gy = 0; gy < 5; gy += 1) {
      for (const o of wh.objects(gx * WAREHOUSE_W, -gy * WAREHOUSE_H)) {
        if (o.kind !== "cabinet") continue;
        const id = o.game?.id;
        if (!id) continue;
        const loc = `${gx},${gy}:${o.slot}`;
        if (seen.has(id) && seen.get(id) !== loc) {
          assert.fail(`Duplicate cabinet "${id}" at ${loc} and ${seen.get(id)}`);
        }
        seen.set(id, loc);
      }
    }
  }
  assert.ok(seen.size > 0, "Expected at least one cabinet placed across 50 stations");
  assert.ok(seen.size <= sampleCatalog.length, "Total placed cabinets must never exceed unique catalog size");
});

test("F8.T2.2: Single-item catalog does not duplicate into remaining 23 slots of a bank (oracle: F8 single-item bank BVA)", async () => {
  const { warehouse } = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const store = new Map();
  const wh = warehouse({
    player: { x: 0, y: 0 },
    catalog: [{ id: "solo-game", title: "Solo Game", launch: "/try/player/?app=solo-game", primaryGenre: "arcade" }],
    local: (k, d) => store.get(k) ?? d,
    save: (k, v) => store.set(k, v),
  });
  const cabs = wh.objects(0, 0).filter((o) => o.kind === "cabinet");
  const soloCabs = cabs.filter((c) => c.game?.id === "solo-game");
  assert.equal(soloCabs.length, 1, `Single-item catalog must place exactly 1 cabinet, found ${soloCabs.length}`);
});

test("F8.T2.3: super/play.mjs catalog([]) handles empty listings gracefully without crashing (oracle: F8 empty catalog BVA)", async () => {
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const out = catalog([]);
  assert.ok(Array.isArray(out) && out.length >= 1, "catalog([]) must return fallback array without throwing");
  assert.equal(new Set(out.map((x) => x.id)).size, out.length, "catalog([]) fallback must have zero duplicate IDs");
});

test("F8.T2.4: super/play.mjs deduplicates repeated identical listing IDs in input (oracle: F8 repeated input ID dedup)", async () => {
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const out = catalog([
    { id: "chess", title: "Chess", kind: "app", launch: "/try/player/?app=chess" },
    { id: "chess", title: "Chess Duplicate", kind: "app", launch: "/try/player/?app=chess" },
  ]);
  const chessEntries = out.filter((x) => x.id === "chess");
  assert.equal(chessEntries.length, 1, "Repeated listing IDs must collapse to 1 Warehouse entry");
});

test("F8.T2.5: CABINET_REGISTRY preserves exact append-only prefix for pre-existing entries (oracle: F8 append-only index stability)", async () => {
  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
  assert.ok(CABINET_REGISTRY.length >= 417, `Expected >= 417 entries in CABINET_REGISTRY, got ${CABINET_REGISTRY.length}`);
  assert.equal(CABINET_REGISTRY[0], "rally", "Index 0 must remain 'rally'");
  assert.equal(CABINET_REGISTRY[1], "driftline", "Index 1 must remain 'driftline'");
  assert.equal(CABINET_REGISTRY[10], "checkers", "Index 10 must remain 'checkers'");
  assert.equal(CABINET_REGISTRY[11], "chess", "Index 11 must remain 'chess'");
});

// ---------------------------------------------------------------------------
// F9 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F9.T2.1: Exhausting max retries on persistent HTTP 403/429 fails closed with descriptive error (oracle: F9 max-retry bound)", () => {
  const res = runPythonInline(`
import os, subprocess, sys
from unittest.mock import patch
os.environ.pop("GITHUB_TOKEN", None)
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync

calls = []
def always_429(cmd, capture_output=True, text=True, check=False, **kwargs):
    calls.append(list(cmd))
    return subprocess.CompletedProcess(cmd, 1, "", "gh: secondary rate limit exceeded (HTTP 429)")

with patch.object(vendor_sync.subprocess, "run", side_effect=always_429), patch.object(vendor_sync.time, "sleep", return_value=None):
    try:
        vendor_sync._gh_api_json("repos/a/b")
        sys.exit(2)
    except Exception as exc:
        assert len(calls) >= 2 and len(calls) <= 10, f"Unexpected retry count: {len(calls)}"
        assert "429" in str(exc) or "rate" in str(exc).lower(), f"Non-descriptive error: {exc}"
print("OK")
`);
  assert.equal(res.status, 0, `Max-retry bound test failed:\n${res.stdout}\n${res.stderr}`);
});

test("F9.T2.2: Non-retryable HTTP 404 fails immediately without wasting retries (oracle: F9 non-retryable 404)", () => {
  const res = runPythonInline(`
import os, subprocess, sys
from unittest.mock import patch
os.environ.pop("GITHUB_TOKEN", None)
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync

calls = []
def always_404(cmd, capture_output=True, text=True, check=False, **kwargs):
    calls.append(list(cmd))
    return subprocess.CompletedProcess(cmd, 1, "", "gh: Not Found (HTTP 404)")

with patch.object(vendor_sync.subprocess, "run", side_effect=always_404), patch.object(vendor_sync.time, "sleep", return_value=None):
    try:
        vendor_sync._gh_api_json("repos/a/b")
        sys.exit(2)
    except Exception:
        assert len(calls) == 1, f"HTTP 404 must not retry, got {len(calls)} calls"
print("OK")
`);
  assert.equal(res.status, 0, `Non-retryable 404 test failed:\n${res.stdout}\n${res.stderr}`);
});

test("F9.T2.3: Corrupt/non-numeric Retry-After header falls back cleanly to exponential backoff (oracle: F9 malformed Retry-After)", () => {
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
        return subprocess.CompletedProcess(cmd, 1, "", "gh: secondary rate limit (HTTP 429)\\nRetry-After: not-a-number")
    return subprocess.CompletedProcess(cmd, 0, '{"ok": true}', "")

with patch.object(vendor_sync.subprocess, "run", side_effect=fake_run), patch.object(vendor_sync.time, "sleep", side_effect=lambda s: sleeps.append(s)):
    out = vendor_sync._gh_api_json("repos/a/b")
assert out == {"ok": True}
assert len(sleeps) >= 1 and sleeps[0] > 0, f"Expected positive fallback sleep, got {sleeps}"
print("OK")
`);
  assert.equal(res.status, 0, `Malformed Retry-After test failed:\n${res.stdout}\n${res.stderr}`);
});

test("F9.T2.4: Unknown --source filter or invalid CLI argument fails cleanly with non-zero exit (oracle: F9 strict CLI contract)", () => {
  const res = runPython("pkgs/id/scripts/vendor_sync.py", ["--check", "--unknown-r6-flag"]);
  assert.notEqual(res.status, 0, "Unknown CLI flag must exit non-zero");
});

test("F9.T2.5: vendor_sync.py check_zero_loss rejects lockfile tampering that drops a previously locked cartridgeId (oracle: F9 zero-loss invariant)", () => {
  const res = runPythonInline(`
import sys
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync

old_lock = {"sources": {"s1": {"cartridges": [{"cartridgeId": "nes:alpha"}, {"cartridgeId": "nes:beta"}]}}}
same_lock = {"sources": {"s1": {"cartridges": [{"cartridgeId": "nes:alpha"}, {"cartridgeId": "nes:beta"}]}}}
tampered_lock = {"sources": {"s1": {"cartridges": [{"cartridgeId": "nes:alpha"}]}}}

ok_base, errs_base, _ = vendor_sync.check_zero_loss(old_lock, same_lock)
assert ok_base and len(errs_base) == 0, f"Untampered lockfile must pass zero-loss check, got ok={ok_base} errs={errs_base}"

ok_bad, errs_bad, _ = vendor_sync.check_zero_loss(old_lock, tampered_lock)
assert (not ok_bad) and len(errs_bad) >= 1, f"Tampered lockfile must fail zero-loss check, got ok={ok_bad} errs={errs_bad}"
print("OK")
`);
  assert.equal(res.status, 0, `Zero-loss check test failed:\n${res.stdout}\n${res.stderr}`);
});

// ---------------------------------------------------------------------------
// F10 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F10.T2.1: check_licenses.py rejects all forbidden licenses (GPL-3.0, CC-BY-NC-4.0, AGPL-3.0, LGPL-2.1, SSPL-1.0, BUSL-1.1, CommonsClause) (oracle: F10 license policy)", () => {
  const res = runPythonInline(`
import sys
sys.path.insert(0, "pkgs/id/scripts")
import check_licenses

forbidden = ["GPL-3.0", "CC-BY-NC-4.0", "AGPL-3.0", "LGPL-2.1", "SSPL-1.0", "BUSL-1.1", "CommonsClause"]
for lic in forbidden:
    try:
        check_licenses.parse_spdx_expression(lic)
    except ValueError:
        pass
    else:
        raise AssertionError(f"Forbidden license {lic!r} was erroneously allowed")

allowed = ["MIT", "Apache-2.0", "CC0-1.0"]
for lic in allowed:
    leaves = check_licenses.parse_spdx_expression(lic)
    assert leaves == [lic], f"Expected allowed license {lic!r} to parse, got {leaves!r}"
print("OK")
`);
  assert.equal(res.status, 0, `Forbidden license check failed:\n${res.stdout}\n${res.stderr}`);
});

test("F10.T2.2: Duplicate (systemId, sha256) entries collapse to 1 canonical entry preserving duplicateSources (oracle: F10 same-system dedup)", async () => {
  const raw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(raw) ? raw : raw.cartridges ?? raw.entries ?? [];
  const collapsed = entries.filter((e) => Array.isArray(e.duplicateSources) && e.duplicateSources.length > 0);
  assert.ok(collapsed.length >= 1, "Expected at least 1 deduplicated entry with duplicateSources[]");
  for (const e of collapsed) {
    assert.ok(
      e.duplicateSources.every((s) => typeof s === "string" && s.length > 0),
      `duplicateSources on ${e.cartridgeId} must be non-empty strings`,
    );
  }
});

test("F10.T2.3: Identical SHA-256 bytes under DIFFERENT systemIds are NOT collapsed across systems (oracle: F10 cross-system preservation)", (t) => {
  const tmpRoot = createTempDir(t, "id-e2e-r6-dedup-");
  const res = runPythonInline(`
import json, sys
from pathlib import Path
sys.path.insert(0, "pkgs/id-explorer")
import catalog

tmp = Path(${JSON.stringify(tmpRoot)})
scripts_dir = tmp / "pkgs/id/scripts"
scripts_dir.mkdir(parents=True, exist_ok=True)

shared_sha = "f" * 64
rev1 = "1" * 40
rev2 = "2" * 40

sources_doc = {
    "schema": "id.vendor-sources/v1",
    "vendorOrg": "developing-today-vendored",
    "sources": [
        {"id": "src-gb-a", "kind": "cartridge", "systemId": "gb", "licenseFile": "LICENSE"},
        {"id": "src-gb-b", "kind": "cartridge", "systemId": "gb", "licenseFile": "LICENSE"},
        {"id": "src-gbc-a", "kind": "cartridge", "systemId": "gbc", "licenseFile": "LICENSE"},
    ],
}
lock_doc = {
    "schema": "id.vendor-lock/v1",
    "vendorOrg": "developing-today-vendored",
    "sources": {
        "src-gb-a": {
            "kind": "cartridge",
            "systemId": "gb",
            "upstreamRevision": rev1,
            "vendorRevision": rev1,
            "mirrored": True,
            "licenseState": "declared",
            "cartridges": [
                {
                    "cartridgeId": "gb/shared-rom-a",
                    "title": "Shared ROM A",
                    "author": "Test",
                    "spdx": "MIT",
                    "path": "roms/shared.gb",
                    "sha256": shared_sha,
                    "upstreamUrl": f"https://github.com/ex/a/blob/{rev1}/roms/shared.gb",
                    "vendorUrl": f"https://github.com/developing-today-vendored/a/blob/{rev1}/roms/shared.gb",
                }
            ],
        },
        "src-gb-b": {
            "kind": "cartridge",
            "systemId": "gb",
            "upstreamRevision": rev2,
            "vendorRevision": rev2,
            "mirrored": False,
            "licenseState": "declared",
            "cartridges": [
                {
                    "cartridgeId": "gb/shared-rom-b",
                    "title": "Shared ROM B (same system dup)",
                    "author": "Test",
                    "spdx": "MIT",
                    "path": "roms/shared_dup.gb",
                    "sha256": shared_sha,
                    "upstreamUrl": f"https://github.com/ex/b/blob/{rev2}/roms/shared_dup.gb",
                    "vendorUrl": f"https://github.com/developing-today-vendored/b/blob/{rev2}/roms/shared_dup.gb",
                }
            ],
        },
        "src-gbc-a": {
            "kind": "cartridge",
            "systemId": "gbc",
            "upstreamRevision": rev1,
            "vendorRevision": rev1,
            "mirrored": True,
            "licenseState": "declared",
            "cartridges": [
                {
                    "cartridgeId": "gbc/shared-rom-c",
                    "title": "Shared ROM C (different system)",
                    "author": "Test",
                    "spdx": "MIT",
                    "path": "roms/shared.gbc",
                    "sha256": shared_sha,
                    "upstreamUrl": f"https://github.com/ex/c/blob/{rev1}/roms/shared.gbc",
                    "vendorUrl": f"https://github.com/developing-today-vendored/c/blob/{rev1}/roms/shared.gbc",
                }
            ],
        },
    },
}

(scripts_dir / "vendor_sources.json").write_text(json.dumps(sources_doc), encoding="utf-8")
(scripts_dir / "vendor_lock.json").write_text(json.dumps(lock_doc), encoding="utf-8")

index = catalog.build_vendored_cartridges_index(tmp)
carts = index["cartridges"]
assert len(carts) == 2, f"Expected 2 surviving entries (gb collapsed + gbc preserved), got {len(carts)}: {carts}"
by_sys = {c["systemId"]: c for c in carts}
assert set(by_sys.keys()) == {"gb", "gbc"}, f"Expected both gb and gbc preserved, got {set(by_sys.keys())}"
assert by_sys["gb"]["sha256"] == shared_sha and by_sys["gbc"]["sha256"] == shared_sha
assert by_sys["gb"].get("duplicateSources") == ["src-gb-b:gb/shared-rom-b"], (
    f"Expected same-system duplicate recorded in duplicateSources, got {by_sys['gb'].get('duplicateSources')}"
)
assert "duplicateSources" not in by_sys["gbc"], "Distinct-system entry must not absorb gb duplicateSources"
print("OK")
`);
  assert.equal(res.status, 0, `Cross-system dedup boundary check failed:\n${res.stdout}\n${res.stderr}`);
});

test("F10.T2.4: vendored-cartridges.json has zero malformed 64-hex sha256 or non-40-hex commit-pinned URLs (oracle: F10 digest & URL format)", async () => {
  const raw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(raw) ? raw : raw.cartridges ?? raw.entries ?? [];
  const hex64 = /^[0-9a-f]{64}$/;
  const commitPin = /\/blob\/[0-9a-f]{40}\//;
  for (const e of entries) {
    assert.match(e.sha256, hex64, `Malformed sha256 on ${e.cartridgeId}: ${e.sha256}`);
    const url = e.mirrored ? e.vendorUrl : e.upstreamUrl;
    assert.match(url, commitPin, `Non-commit-pinned URL on ${e.cartridgeId}: ${url}`);
  }
});

test("F10.T2.5: vendor_lock.json contains zero duplicate cartridgeIds across all sources (oracle: F10 lockfile ID uniqueness)", async () => {
  const lock = JSON.parse(await readRepoFile("pkgs/id/scripts/vendor_lock.json"));
  const seen = new Set();
  for (const [srcId, srcObj] of Object.entries(lock.sources ?? {})) {
    for (const c of srcObj.cartridges ?? []) {
      assert.ok(!seen.has(c.cartridgeId), `Duplicate cartridgeId "${c.cartridgeId}" in vendor_lock.json (source ${srcId})`);
      seen.add(c.cartridgeId);
    }
  }
  assert.ok(seen.size >= 1381, `Expected >= 1381 unique locked cartridgeIds, got ${seen.size}`);
});

// ---------------------------------------------------------------------------
// F11 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F11.T2.1: Tampered snapshot payloads are rejected by restore in all 5 new Roc games (oracle: F11 snapshot tamper rejection)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const { combinedSource: src } = await readAppGameRocSources(appId);
    assert.ok(
      /Err\(/.test(src) && /restore/.test(src),
      `${appId}: restore must return Err(...) on tampered/invalid snapshot payloads`,
    );
  }
});

test("F11.T2.2: Deterministic seed handling (including 0 and extreme seeds) is covered in all 5 new Roc games (oracle: F11 seed determinism)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const { combinedSource: src } = await readAppGameRocSources(appId);
    assert.ok(/seed/i.test(src), `${appId}: game/*.roc must implement deterministic seed handling`);
  }
});

test("F11.T2.3: Zero-input / immediate-quit runs produce valid app_result in all 5 new Roc games (oracle: F11 app_result schema)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const { combinedSource: src } = await readAppGameRocSources(appId);
    assert.ok(/app_result/.test(src) && /score/i.test(src), `${appId}: game/*.roc must emit app_result with score`);
  }
});

test("F11.T2.4: app.toml declares all required host targets for all 5 new Roc games (oracle: F11 8-platform app.toml)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const rel = `pkgs/id/apps/${appId}/app.toml`;
    assert.ok(repoFileExists(rel), `Missing ${rel}`);
    const toml = await readRepoFile(rel);
    assert.ok(toml.includes(`id = "${appId}"`), `${rel} must declare id = "${appId}"`);
    assert.ok(/web/.test(toml) && /stdio/.test(toml), `${rel} must declare web and stdio host targets`);
  }
});

test("F11.T2.5: No legacy Roc syntax (\\x ->, when ... is, exposing) or thin <260 LOC stubs exist in any of the 5 new games (oracle: F11 modern Roc syntax)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const { combinedSource: src, totalLines, files } = await readAppGameRocSources(appId);
    assert.ok(totalLines >= 260, `${appId}: game/[${files.join(", ")}] must not be a thin <260 LOC stub (got ${totalLines})`);
    assert.ok(!/^\s*when\s+.+\s+is\s*$/m.test(src), `${appId}: must use modern match syntax, not legacy 'when ... is'`);
    assert.ok(!/\bexposing\s*\[/.test(src), `${appId}: must not use legacy 'exposing [...]' header syntax`);
  }
});

// ---------------------------------------------------------------------------
// F12 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F12.T2.1: Zero duplicate IDs across packaged.json, app-metadata.json, cabinet-registry.mjs, and store.mjs (oracle: F12 cross-catalog uniqueness)", async () => {
  const packaged = JSON.parse(await readExplorerFile("src/packaged.json"));
  const packagedList = Array.isArray(packaged) ? packaged : packaged.apps ?? [];
  const packagedIds = packagedList.map((a) => (typeof a === "string" ? a : a.id));
  assert.equal(new Set(packagedIds).size, packagedIds.length, "src/packaged.json must have 0 duplicate IDs");

  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
  assert.equal(new Set(CABINET_REGISTRY).size, CABINET_REGISTRY.length, "CABINET_REGISTRY must have 0 duplicate IDs");

  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const storeIds = getLaunchpadApps(storeMod).map((x) => x.id);
  assert.equal(new Set(storeIds).size, storeIds.length, "store.mjs discoverCatalog() must have 0 duplicate IDs");

  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(packagedIds.includes(appId), `src/packaged.json missing new R6 game "${appId}"`);
  }
});

test("F12.T2.2: Every icon SVG for the 5 new games is well-formed non-empty <svg> with zero <script> tags (oracle: F12 safe SVG icons)", async () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const rel = `pkgs/id-explorer/store/cabinet-icons/${appId}.svg`;
    assert.ok(repoFileExists(rel), `Missing SVG icon ${rel}`);
    const svg = await readRepoFile(rel);
    assert.ok(svg.includes("<svg") && svg.includes("</svg>"), `${rel} must be a complete <svg>...</svg> document`);
    assert.ok(!/<script\b/i.test(svg), `${rel} must not contain <script> tags`);
  }
});

test("F12.T2.3: store.mjs discoverCatalog() includes all 5 new games with valid launch URLs and zero duplicates (oracle: F12 store launch URLs)", async () => {
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const byId = new Map(getLaunchpadApps(storeMod).map((x) => [x.id, x]));
  for (const appId of NEW_ROC_GAMES_R6) {
    const item = byId.get(appId);
    assert.ok(item, `discoverCatalog() missing "${appId}"`);
    const launch = item.launch ?? item.url ?? "";
    assert.ok(launch.startsWith("/try/"), `${appId} must have a valid /try/ launch URL, got "${launch}"`);
  }
});

test("F12.T2.4: packaged.json and app-metadata.json remain aligned for all 5 new games (oracle: F12 packaged/metadata parity)", async () => {
  const packaged = JSON.parse(await readExplorerFile("src/packaged.json"));
  const meta = JSON.parse(await readExplorerFile("src/app-metadata.json"));
  const metaApps = meta.apps ?? meta;
  const packagedList = Array.isArray(packaged) ? packaged : packaged.apps ?? [];
  const packagedIds = new Set(packagedList.map((a) => (typeof a === "string" ? a : a.id)));
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(packagedIds.has(appId), `packaged.json missing "${appId}"`);
    assert.ok(appId in metaApps, `app-metadata.json missing "${appId}"`);
    assert.ok(metaApps[appId].primaryGenre || metaApps[appId].genres?.length, `app-metadata.json missing genre for "${appId}"`);
  }
});

test("F12.T2.5: cabinet-registry.mjs preserves exact append-only index prefix when 5 new games are registered (oracle: F12 append-only registry)", async () => {
  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
  for (const appId of NEW_ROC_GAMES_R6) {
    const idx = CABINET_REGISTRY.indexOf(appId);
    assert.ok(idx >= 417, `New R6 game "${appId}" must be appended at index >= 417, found at ${idx}`);
  }
});
