#!/usr/bin/env python3
"""Unit tests for pkgs/id/scripts/vendor_sync.py (stdlib unittest)."""

from __future__ import annotations

import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "vendor_sync.py"
SOURCES_FILE = HERE / "vendor_sources.json"
LOCK_FILE = HERE / "vendor_lock.json"

SPEC = importlib.util.spec_from_file_location("vendor_sync", SCRIPT)
MOD = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MOD)


SHA_A = "761e3ffc63f43e6a849e80714122feff2afca208"
SHA_B = "b3dbc026f30349f89e088e2fafcc012f792d887c"


def _make_lock(sources: dict) -> dict:
    return {
        "schema": MOD.LOCK_SCHEMA,
        "vendorOrg": "developing-today-vendored",
        "generatedBy": "pkgs/id/scripts/vendor_sync.py",
        "sources": sources,
    }


def _make_cart(cid: str, path: str, sha_commit: str = SHA_A, data: bytes = b"rom") -> dict:
    return {
        "cartridgeId": cid,
        "path": path,
        "title": cid,
        "author": "Author",
        "spdx": "MIT",
        "licenseState": "declared",
        "sha256": hashlib.sha256(data).hexdigest(),
        "upstreamUrl": f"https://github.com/org/repo/blob/{sha_commit}/{path}",
        "vendorUrl": f"https://github.com/developing-today-vendored/repo/blob/{sha_commit}/{path}",
    }


def _make_source_lock(sid: str, carts: list[dict], **overrides) -> dict:
    base = {
        "id": sid,
        "kind": "cartridge",
        "systemId": "tic80",
        "upstreamUrl": f"https://github.com/org/repo/tree/{SHA_A}",
        "upstreamRevision": SHA_A,
        "vendorUrl": f"https://github.com/developing-today-vendored/repo/tree/{SHA_A}",
        "vendorRevision": SHA_A,
        "mirrored": True,
        "declaredSpdx": "MIT",
        "detectedSpdx": "MIT",
        "licenseState": "declared",
        "copyleftFamily": "none",
        "cartridgeCount": len(carts),
        "cartridges": carts,
    }
    base.update(overrides)
    return base


class VendorSyncTests(unittest.TestCase):
    def test_strict_cli_argument_contract_exit_2(self):
        # Oracle (#3352): missing mode, conflicting modes, unknown flags,
        # abbreviated flags, stray positionals, and empty values exit 2.
        for bad_args in (
            [],
            ["--check", "--sync"],
            ["--sync", "--mirror"],
            ["--unknown-flag"],
            ["--ch"],
            ["--check", "stray-positional"],
            ["--check", "--source", ""],
            ["--check", "--sources-file", "   "],
            ["--check", "--lock-file", ""],
        ):
            res = subprocess.run(
                [sys.executable, "-I", "-B", str(SCRIPT), *bad_args],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res.returncode, 2, msg=f"args={bad_args}, stderr={res.stderr}")

    def test_real_vendor_lock_passes_offline_check(self):
        # Oracle: committed vendor_sources.json + vendor_lock.json pass offline --check.
        self.assertTrue(SOURCES_FILE.is_file(), "vendor_sources.json must exist")
        self.assertTrue(LOCK_FILE.is_file(), "vendor_lock.json must exist")
        res = subprocess.run(
            [sys.executable, "-I", "-B", str(SCRIPT), "--check", "--json"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(res.returncode, 0, msg=res.stderr)
        payload = json.loads(res.stdout)
        self.assertTrue(payload["ok"])
        sources_doc = json.loads(SOURCES_FILE.read_text(encoding="utf-8"))
        expected_sources = len(sources_doc["sources"])
        self.assertGreaterEqual(expected_sources, 45)
        self.assertEqual(payload["sourcesChecked"], expected_sources)
        self.assertGreaterEqual(payload["mirroredSources"], 0)
        self.assertLessEqual(payload["mirroredSources"], expected_sources)
        self.assertGreaterEqual(payload["totalCartridges"], 200)

    def test_auto_discovery_glob_mode(self):
        # Oracle: glob mode discovers matching files, excludes excludePatterns,
        # extracts header metadata, computes genuine sha256, and pins 40-char SHA URLs.
        source = {
            "id": "tic80",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamOwner": "nesbox",
            "upstreamRepo": "TIC-80",
            "defaultBranch": "main",
            "vendorRepo": "TIC-80",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "discovery": {
                "mode": "glob",
                "includePatterns": ["demos/*.lua", "demos/bunny/*.lua"],
                "excludePatterns": ["demos/skip.lua"],
            },
        }
        files = {
            "demos/fire.lua": b"-- title: Fire Demo\n-- author: Nesbox\nfunction TIC() end\n",
            "demos/bunny/mark.lua": b"-- title: Bunny Mark\nfunction TIC() end\n",
            "demos/skip.lua": b"-- skipped",
            "README.md": b"readme",
        }
        carts = MOD.discover_cartridges(
            source,
            list(files.keys()),
            SHA_A,
            SHA_A,
            "developing-today-vendored",
            lambda p: files[p],
            max_workers=1,
        )
        self.assertEqual([c["cartridgeId"] for c in carts], ["tic80/fire", "tic80/mark"])
        self.assertEqual(carts[0]["title"], "Fire Demo")
        self.assertEqual(carts[0]["author"], "Nesbox")
        self.assertEqual(
            carts[0]["sha256"], hashlib.sha256(files["demos/fire.lua"]).hexdigest()
        )
        self.assertIn(f"/blob/{SHA_A}/demos/fire.lua", carts[0]["vendorUrl"])

    def test_auto_discovery_project_dir_mode(self):
        # Oracle: project-dir mode derives kebab-case slugs from project dirs and
        # hashes build files or prebuilt .v32 files.
        source = {
            "id": "libdragon",
            "kind": "cartridge",
            "systemId": "n64",
            "upstreamOwner": "DragonMinded",
            "upstreamRepo": "libdragon",
            "defaultBranch": "trunk",
            "vendorRepo": "libdragon",
            "declaredSpdx": "Unlicense",
            "copyleftFamily": "none",
            "discovery": {
                "mode": "project-dir",
                "includePatterns": ["examples/*/Makefile"],
                "excludePatterns": ["examples/Makefile"],
            },
        }
        files = {
            "examples/Makefile": b"all:",
            "examples/helloworld/Makefile": b"BUILD_DIR=build\n",
            "examples/audioplayer/Makefile": b"BUILD_DIR=build2\n",
        }
        carts = MOD.discover_cartridges(
            source,
            list(files.keys()),
            SHA_B,
            SHA_B,
            "developing-today-vendored",
            lambda p: files[p],
            max_workers=1,
        )
        self.assertEqual(
            [c["cartridgeId"] for c in carts],
            ["n64/audioplayer", "n64/helloworld"],
        )
        self.assertEqual(
            carts[1]["sha256"],
            hashlib.sha256(files["examples/helloworld/Makefile"]).hexdigest(),
        )

    def test_auto_discovery_manifest_json_mode(self):
        # Oracle: manifest-json mode reads programs.json and hashes referenced ROMs.
        source = {
            "id": "demo-archive",
            "kind": "cartridge",
            "systemId": "chip8",
            "upstreamOwner": "owner",
            "upstreamRepo": "archive",
            "defaultBranch": "master",
            "vendorRepo": "archive",
            "declaredSpdx": "CC0-1.0",
            "copyleftFamily": "none",
            "discovery": {
                "mode": "manifest-json",
                "manifestPath": "programs.json",
                "includePatterns": ["roms/*.ch8"],
                "excludePatterns": [],
            },
        }
        rom_bytes = b"\x00\xe0\x60\x01"
        files = {
            "programs.json": json.dumps(
                {"alphaGame": {"title": "Alpha Game", "authors": ["Jane"], "path": "roms/alphaGame.ch8"}}
            ).encode("utf-8"),
            "roms/alphaGame.ch8": rom_bytes,
        }
        carts = MOD.discover_cartridges(
            source,
            list(files.keys()),
            SHA_A,
            SHA_A,
            "developing-today-vendored",
            lambda p: files[p],
            max_workers=1,
        )
        self.assertEqual(len(carts), 1)
        self.assertEqual(carts[0]["cartridgeId"], "chip8/alpha-game")
        self.assertEqual(carts[0]["title"], "Alpha Game")
        self.assertEqual(carts[0]["author"], "Jane")
        self.assertEqual(carts[0]["sha256"], hashlib.sha256(rom_bytes).hexdigest())

    def test_zero_loss_regression_guard_allows_additions_and_fails_on_loss(self):
        # Oracle: adding cartridges passes; removing any cartridge or source fails closed
        # and lists every lost cartridgeId.
        c1 = _make_cart("tic80/alpha", "demos/alpha.lua")
        c2 = _make_cart("tic80/beta", "demos/beta.lua")
        c3 = _make_cart("tic80/gamma", "demos/gamma.lua")

        prev = _make_lock({"tic80": _make_source_lock("tic80", [c1, c2])})
        next_add = _make_lock({"tic80": _make_source_lock("tic80", [c1, c2, c3])})
        ok, errs, added = MOD.check_zero_loss(prev, next_add)
        self.assertTrue(ok, msg=errs)
        self.assertEqual(errs, [])
        self.assertEqual(added["tic80"], 1)

        next_loss = _make_lock({"tic80": _make_source_lock("tic80", [c1, c3])})
        ok_loss, errs_loss, _ = MOD.check_zero_loss(prev, next_loss)
        self.assertFalse(ok_loss)
        self.assertTrue(any("tic80/beta" in e for e in errs_loss), msg=errs_loss)

        next_missing_src = _make_lock({})
        ok_src, errs_src, _ = MOD.check_zero_loss(prev, next_missing_src)
        self.assertFalse(ok_src)
        self.assertTrue(any("REGRESSION_SOURCE_REMOVED" in e for e in errs_src), msg=errs_src)

    def test_spdx_and_license_state_rejection_in_lock_validation(self):
        # Oracle: GPL, NC, unknown, and disagreement states fail closed in validate_lock_file.
        cfg = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored",
            "sources": [
                {
                    "id": "tic80",
                    "kind": "cartridge",
                    "systemId": "tic80",
                    "upstreamOwner": "nesbox",
                    "upstreamRepo": "TIC-80",
                    "defaultBranch": "main",
                    "vendorRepo": "TIC-80",
                    "declaredSpdx": "MIT",
                    "copyleftFamily": "none",
                    "licenseFile": "LICENSE",
                    "licenseEvidence": "MIT",
                    "discovery": {"mode": "glob", "includePatterns": ["*.lua"], "excludePatterns": []},
                }
            ],
        }
        c_ok = _make_cart("tic80/a", "demos/a.lua")
        for bad_overrides in (
            {"declaredSpdx": "GPL-3.0-only", "detectedSpdx": "GPL-3.0-only"},
            {"declaredSpdx": "CC-BY-NC-4.0", "detectedSpdx": "NOASSERTION"},
            {"licenseState": "unknown", "declaredSpdx": "", "detectedSpdx": "NOASSERTION"},
            {"licenseState": "disagreement", "declaredSpdx": "MIT", "detectedSpdx": "Apache-2.0"},
        ):
            lock = _make_lock({"tic80": _make_source_lock("tic80", [c_ok], **bad_overrides)})
            errs = MOD.validate_lock_file(cfg, lock)
            self.assertTrue(errs, msg=f"expected errors for {bad_overrides}")

    def test_commit_sha_url_enforcement_rejects_branch_and_tag_refs(self):
        # Oracle: branch/tag URLs in upstreamUrl or vendorUrl fail closed.
        cfg = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored",
            "sources": [
                {
                    "id": "tic80",
                    "kind": "cartridge",
                    "systemId": "tic80",
                    "upstreamOwner": "nesbox",
                    "upstreamRepo": "TIC-80",
                    "defaultBranch": "main",
                    "vendorRepo": "TIC-80",
                    "declaredSpdx": "MIT",
                    "copyleftFamily": "none",
                    "licenseFile": "LICENSE",
                    "licenseEvidence": "MIT",
                    "discovery": {"mode": "glob", "includePatterns": ["*.lua"], "excludePatterns": []},
                }
            ],
        }
        c_ok = _make_cart("tic80/a", "demos/a.lua")
        for bad_url in (
            "https://github.com/developing-today-vendored/TIC-80/tree/main",
            "https://github.com/developing-today-vendored/TIC-80/tree/v1.0.0",
            f"https://github.com/developing-today-vendored/TIC-80/refs/heads/{SHA_A}",
            f"https://github.com/developing-today-vendored/TIC-80/tree/{SHA_B}",
            f"https://github.com/developing-today-vendored/TIC-80/tree/{SHA_A}/../../../../evil/repo/tree/develop",
            f"https://github.com/developing-today-vendored/TIC-80/tree/{SHA_A}/%2e%2e/%2e%2e/tree/develop",
            f"https://github.com./developing-today-vendored/TIC-80/tree/develop/{SHA_A}",
        ):
            lock = _make_lock({"tic80": _make_source_lock("tic80", [c_ok], vendorUrl=bad_url)})
            errs = MOD.validate_lock_file(cfg, lock)
            self.assertTrue(errs, msg=f"expected error for bad vendorUrl {bad_url}")

    def test_full_sync_fails_closed_when_source_removed_from_vendor_sources(self):
        # Oracle (C1-1): full --sync --dry-run (args.source=None) must fail closed with
        # exit 1 and REGRESSION_SOURCE_REMOVED when a previously locked source is dropped
        # from vendor_sources.json, before mutating lockfile or calling mirror APIs.
        surviving_src = {
            "id": "tic80",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamOwner": "nesbox",
            "upstreamRepo": "TIC-80",
            "defaultBranch": "main",
            "vendorRepo": "TIC-80",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["demos/*.lua"], "excludePatterns": []},
        }
        c_tic = _make_cart("tic80/alpha", "demos/alpha.lua")
        c_chip8 = _make_cart("chip8/1dcell", "roms/1dcell.ch8")
        tic_lock_rec = _make_source_lock("tic80", [c_tic])
        chip8_lock_rec = _make_source_lock("chip8-archive", [c_chip8], systemId="chip8")

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            sources_path = tmp / "vendor_sources.json"
            lock_path = tmp / "vendor_lock.json"
            sources_path.write_text(
                json.dumps(
                    {
                        "schema": MOD.SOURCES_SCHEMA,
                        "vendorOrg": "developing-today-vendored",
                        "sources": [surviving_src],
                    }
                ),
                encoding="utf-8",
            )
            lock_path.write_text(
                json.dumps(_make_lock({"tic80": tic_lock_rec, "chip8-archive": chip8_lock_rec})),
                encoding="utf-8",
            )

            stderr_buf = io.StringIO()
            with (
                mock.patch.object(MOD, "sync_source_live", return_value=dict(tic_lock_rec)),
                contextlib.redirect_stderr(stderr_buf),
            ):
                rc = MOD.main(
                    [
                        "--sync",
                        "--dry-run",
                        "--sources-file",
                        str(sources_path),
                        "--lock-file",
                        str(lock_path),
                    ]
                )
            self.assertEqual(rc, 1, msg=f"expected rc=1, stderr={stderr_buf.getvalue()}")
            self.assertIn("REGRESSION_SOURCE_REMOVED", stderr_buf.getvalue())
            self.assertIn("chip8-archive", stderr_buf.getvalue())

    def test_tier5_validate_lock_file_rejects_wrong_host_and_spdx_mismatch(self):
        # Oracle (Tier 5 #3): lockfile URLs must match configured GitHub owner/repo and
        # vendorOrg/vendorRepo, and declaredSpdx must match vendor_sources.json.
        cfg = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored",
            "sources": [
                {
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
                }
            ],
        }
        bad_host_lock = _make_lock(
            {
                "demo": _make_source_lock(
                    "demo",
                    [_make_cart("tic80/a", "a.tic")],
                    declaredSpdx="BSD-2-Clause",
                    detectedSpdx="BSD-2-Clause",
                    upstreamUrl=f"https://evil.example/tree/v1.0.0/{SHA_A}",
                )
            }
        )
        errs_host = MOD.validate_lock_file(cfg, bad_host_lock)
        self.assertTrue(any("must start with" in e for e in errs_host), msg=errs_host)

        bad_spdx_lock = _make_lock(
            {
                "demo": _make_source_lock(
                    "demo",
                    [_make_cart("tic80/a", "a.tic")],
                    declaredSpdx="MIT",
                    detectedSpdx="MIT",
                )
            }
        )
        errs_spdx = MOD.validate_lock_file(cfg, bad_spdx_lock)
        self.assertTrue(any("declaredSpdx" in e for e in errs_spdx), msg=errs_spdx)

    def test_tier5_discover_cartridges_blocks_path_traversal_and_unsafe_ids(self):
        # Oracle (Tier 5 #5): inventoryPath and entry['id'] cannot escape repo_root / roms dir.
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            repo = base / "repo"
            repo.mkdir()
            (base / "outside.json").write_text('{"entries": []}', encoding="utf-8")
            (base / "outside.ch8").write_bytes(b"SECRET")

            src_escape_inv = {
                "id": "chip8-escape",
                "kind": "cartridge",
                "systemId": "chip8",
                "upstreamOwner": "JohnEarnest",
                "upstreamRepo": "chip8Archive",
                "vendorRepo": "chip8Archive",
                "declaredSpdx": "CC0-1.0",
                "discovery": {"mode": "manifest-json", "inventoryPath": "../outside.json"},
            }
            with self.assertRaises(MOD.PolicyError):
                MOD.discover_cartridges(
                    src_escape_inv, [], SHA_A, SHA_A, "developing-today-vendored",
                    lambda _: b"", repo_root=repo,
                )

            inv_dir = repo / "cartridges"
            (inv_dir / "roms").mkdir(parents=True)
            (inv_dir / "inventory.json").write_text(
                json.dumps({"entries": [{"id": "../../outside", "verdict": "ALLOW_BASE_CHIP8"}]}),
                encoding="utf-8",
            )
            src_escape_id = {
                **src_escape_inv,
                "discovery": {"mode": "manifest-json", "inventoryPath": "cartridges/inventory.json"},
            }
            with self.assertRaises(MOD.PolicyError):
                MOD.discover_cartridges(
                    src_escape_id, [], SHA_A, SHA_A, "developing-today-vendored",
                    lambda _: b"", repo_root=repo,
                )

    def test_tier5_validate_sources_config_rejects_traversal_and_flag_injection(self):
        # Oracle (Tier 5 #5): vendorOrg, upstreamOwner, upstreamRepo, vendorRepo, and defaultBranch
        # reject path traversal, query params, leading dashes, and whitespace.
        bad_cfg = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored/../evil",
            "sources": [
                {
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
                }
            ],
        }
        errs = MOD.validate_sources_config(bad_cfg)
        self.assertTrue(any("vendorOrg" in e for e in errs), msg=errs)
        self.assertTrue(any("upstreamOwner" in e for e in errs), msg=errs)
        self.assertTrue(any("upstreamRepo" in e for e in errs), msg=errs)
        self.assertTrue(any("vendorRepo" in e for e in errs), msg=errs)
        self.assertTrue(any("defaultBranch" in e for e in errs), msg=errs)

    def test_generic_filenames_repo_slug_and_extended_text_metadata(self):
        # Oracle: root-level generic filenames (output.rom, output.ulx, cart.p8, dist/game.p8)
        # derive clean repo-based slugs, and _extract_text_metadata scans .p8/.tal/.asm/.s/.6502/.8o/.mkcd.
        self.assertEqual(MOD._derive_slug_from_path("output.rom", "glob", repo_name="dreloc.rom"), "dreloc")
        self.assertEqual(
            MOD._derive_slug_from_path("output.ulx", "glob", repo_name="the-archive-public"),
            "the-archive-public",
        )
        self.assertEqual(MOD._derive_slug_from_path("cart.p8", "glob", repo_name="tac08"), "tac08")
        self.assertEqual(MOD._derive_slug_from_path("dist/game.p8", "glob", repo_name="scumm-8"), "scumm-8")

        for ext, comment in (
            (".p8", "--"),
            (".tal", ";"),
            (".asm", ";"),
            (".s", "//"),
            (".6502", ";"),
            (".8o", "#"),
            (".mkcd", "//"),
        ):
            payload = f"{comment} title: Sample {ext}\n{comment} author: Tester\n".encode("utf-8")
            title, author = MOD._extract_text_metadata(f"game{ext}", payload)
            self.assertEqual(title, f"Sample {ext}", msg=f"ext={ext}")
            self.assertEqual(author, "Tester", msg=f"ext={ext}")

    def test_validate_lock_file_rejects_cross_source_duplicate_cartridge_ids(self):
        # Oracle: validate_lock_file enforces global cartridgeId uniqueness across all
        # sources (both unfiltered and with source_filter) and names both colliding sources.
        cfg = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored",
            "sources": [
                {
                    "id": "gba-butano",
                    "kind": "cartridge",
                    "systemId": "gba",
                    "upstreamOwner": "org",
                    "upstreamRepo": "repo",
                    "defaultBranch": "main",
                    "vendorRepo": "repo",
                    "declaredSpdx": "MIT",
                    "copyleftFamily": "none",
                    "licenseFile": "LICENSE",
                    "licenseEvidence": "MIT",
                },
                {
                    "id": "gba-tests",
                    "kind": "cartridge",
                    "systemId": "gba",
                    "upstreamOwner": "org",
                    "upstreamRepo": "repo",
                    "defaultBranch": "main",
                    "vendorRepo": "repo",
                    "declaredSpdx": "MIT",
                    "copyleftFamily": "none",
                    "licenseFile": "LICENSE",
                    "licenseEvidence": "MIT",
                },
            ],
        }
        c1 = _make_cart("gba/sram", "examples/sram/Makefile", data=b"butano-sram")
        c2 = _make_cart("gba/sram", "save/sram.gba", data=b"tests-sram")
        lock = _make_lock(
            {
                "gba-butano": _make_source_lock("gba-butano", [c1], systemId="gba"),
                "gba-tests": _make_source_lock("gba-tests", [c2], systemId="gba"),
            }
        )

        errs_all = MOD.validate_lock_file(cfg, lock)
        self.assertTrue(
            any("gba/sram" in e and "gba-butano" in e and "gba-tests" in e for e in errs_all),
            msg=errs_all,
        )

        errs_filtered = MOD.validate_lock_file(cfg, lock, source_filter="gba-tests")
        self.assertTrue(
            any("gba/sram" in e and "gba-butano" in e and "gba-tests" in e for e in errs_filtered),
            msg=errs_filtered,
        )

    def test_disambiguate_cross_source_cartridge_ids_preserves_locked_and_resolves_collisions(self):
        # Oracle: cross-source collisions are deterministically disambiguated into valid
        # CARTRIDGE_ID_RE slugs while preserving previously locked (sourceId, cartridgeId) owners.
        next_sources = {
            "gba-butano": _make_source_lock(
                "gba-butano",
                [_make_cart("gba/sram", "examples/sram/Makefile", data=b"a")],
                systemId="gba",
            ),
            "gba-tests": _make_source_lock(
                "gba-tests",
                [_make_cart("gba/sram", "save/sram.gba", data=b"b")],
                systemId="gba",
            ),
            "uxn-ios-roms": _make_source_lock(
                "uxn-ios-roms",
                [_make_cart("uxn/piano", "roms/demos/piano.rom", data=b"c")],
                systemId="uxn",
            ),
            "uxnds-roms": _make_source_lock(
                "uxnds-roms",
                [_make_cart("uxn/piano", "uxn/piano.rom", data=b"d")],
                systemId="uxn",
            ),
        }
        renames = MOD.disambiguate_cross_source_cartridge_ids(next_sources)
        self.assertEqual(next_sources["gba-butano"]["cartridges"][0]["cartridgeId"], "gba/sram")
        self.assertEqual(next_sources["gba-tests"]["cartridges"][0]["cartridgeId"], "gba/tests-sram")
        self.assertEqual(next_sources["uxn-ios-roms"]["cartridges"][0]["cartridgeId"], "uxn/piano")
        self.assertEqual(
            next_sources["uxnds-roms"]["cartridges"][0]["cartridgeId"], "uxn/uxnds-roms-piano"
        )
        self.assertEqual(
            renames,
            {
                "gba-tests": [("gba/sram", "gba/tests-sram")],
                "uxnds-roms": [("uxn/piano", "uxn/uxnds-roms-piano")],
            },
        )
        all_ids = [
            c["cartridgeId"]
            for s in next_sources.values()
            for c in s["cartridges"]
        ]
        self.assertEqual(len(all_ids), len(set(all_ids)))
        for cid in all_ids:
            self.assertRegex(cid, MOD.CARTRIDGE_ID_RE)

        # Preserve already-locked owner even when a lexicographically earlier source collides.
        prev_lock = _make_lock(
            {
                "z-existing": _make_source_lock(
                    "z-existing",
                    [_make_cart("tic80/fire", "demos/fire.lua", data=b"old")],
                    systemId="tic80",
                )
            }
        )
        next_with_prev = {
            "a-new": _make_source_lock(
                "a-new",
                [_make_cart("tic80/fire", "carts/fire.lua", data=b"new")],
                systemId="tic80",
            ),
            "z-existing": _make_source_lock(
                "z-existing",
                [_make_cart("tic80/fire", "demos/fire.lua", data=b"old")],
                systemId="tic80",
            ),
        }
        MOD.disambiguate_cross_source_cartridge_ids(next_with_prev, prev_lock=prev_lock)
        self.assertEqual(next_with_prev["z-existing"]["cartridges"][0]["cartridgeId"], "tic80/fire")
        self.assertEqual(next_with_prev["a-new"]["cartridges"][0]["cartridgeId"], "tic80/a-new-fire")

        # Fallback chain when source_tag-slug and sid-slug are already taken.
        next_fallback = {
            "gba-alpha": _make_source_lock(
                "gba-alpha",
                [
                    _make_cart("gba/sram", "a.gba", data=b"1"),
                    _make_cart("gba/tests-sram", "b.gba", data=b"2"),
                    _make_cart("gba/gba-tests-sram", "c.gba", data=b"3"),
                ],
                systemId="gba",
            ),
            "gba-tests": _make_source_lock(
                "gba-tests",
                [_make_cart("gba/sram", "save/sram.gba", data=b"4")],
                systemId="gba",
            ),
        }
        MOD.disambiguate_cross_source_cartridge_ids(next_fallback)
        self.assertEqual(
            next_fallback["gba-tests"]["cartridges"][0]["cartridgeId"], "gba/gba-tests-sram-2"
        )

    def test_discover_cartridges_generic_parent_sample_and_examples_title_fallback(self):
        # Oracle: generic filenames under sample/ or examples/ fall back to humanized slug
        # instead of using "sample" or "examples" as the cartridge title.
        source = {
            "id": "uxn-dreloc",
            "kind": "cartridge",
            "systemId": "uxn",
            "upstreamOwner": "owner",
            "upstreamRepo": "dreloc.rom",
            "defaultBranch": "main",
            "vendorRepo": "dreloc.rom",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "discovery": {
                "mode": "glob",
                "includePatterns": ["examples/output.rom"],
                "excludePatterns": [],
            },
        }
        carts = MOD.discover_cartridges(
            source,
            ["examples/output.rom"],
            SHA_A,
            SHA_A,
            "developing-today-vendored",
            lambda _: b"\x00\x01",
            max_workers=1,
        )
        self.assertEqual(len(carts), 1)
        self.assertEqual(carts[0]["cartridgeId"], "uxn/dreloc")
        self.assertEqual(carts[0]["title"], "dreloc")


if __name__ == "__main__":
    unittest.main()
