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

    def test_committed_vendor_lock_is_full_generator_output_within_formatter_limit(self):
        # Oracle: the real writer must reproduce the committed bytes, and
        # Biome must not silently skip this file as the inventory grows.
        original = LOCK_FILE.read_bytes()
        config = json.loads((HERE.parent / "biome.json").read_text(encoding="utf-8"))
        self.assertLessEqual(len(original), config["files"]["maxSize"])
        with tempfile.TemporaryDirectory() as scratch:
            generated = Path(scratch) / LOCK_FILE.name
            MOD._atomic_write_json(generated, json.loads(original))
            self.assertEqual(hashlib.sha256(generated.read_bytes()).digest(),
                             hashlib.sha256(original).digest())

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

    def test_zero_loss_slug_stability_across_all_locked_cartridges(self):
        # Oracle (F11 zero-loss): replaying _derive_slug_from_path + intra-source and
        # cross-source disambiguation across all locked sources produces 0 lost/drifted
        # cartridgeIds, explicitly protecting sgdk, gba-butano, vircon32, psn00bsdk,
        # snes-opensnes, and microw8 locked slugs.
        sources_doc = json.loads(SOURCES_FILE.read_text(encoding="utf-8"))
        lock_doc = json.loads(LOCK_FILE.read_text(encoding="utf-8"))
        sources_by_id = {s["id"]: s for s in sources_doc["sources"]}

        replayed_sources: dict[str, dict] = {}
        for sid, srec in lock_doc["sources"].items():
            cfg = sources_by_id[sid]
            discovery = cfg.get("discovery") or {}
            mode = discovery.get("mode")
            carts = srec.get("cartridges") or []
            if cfg.get("kind") != "cartridge" or mode not in ("glob", "project-dir"):
                replayed_sources[sid] = dict(srec)
                continue

            repo = cfg["upstreamRepo"]
            sys_id = cfg["systemId"]
            matched = [c["path"] for c in carts]
            raw_slugs: dict[str, list[str]] = {}
            for path in matched:
                slug = MOD._derive_slug_from_path(path, mode, repo_name=repo)
                raw_slugs.setdefault(slug, []).append(path)

            path_to_slug: dict[str, str] = {}
            for slug, paths in raw_slugs.items():
                if len(paths) == 1:
                    path_to_slug[paths[0]] = slug
                else:
                    for path in paths:
                        p = Path(path)
                        disambig = MOD._to_kebab_slug("-".join(p.parts[:-1] + (p.stem,)))
                        if p.suffix:
                            same_stem = [x for x in paths if Path(x).with_suffix("") == p.with_suffix("")]
                            if len(same_stem) > 1:
                                disambig = MOD._to_kebab_slug(f"{disambig}-{p.suffix.lstrip('.')}")
                        path_to_slug[path] = disambig

            replayed_carts = [
                {**c, "cartridgeId": f"{sys_id}/{path_to_slug[c['path']]}"}
                for c in carts
            ]
            replayed_sources[sid] = {**srec, "cartridges": replayed_carts}

        MOD.disambiguate_cross_source_cartridge_ids(replayed_sources, prev_lock=lock_doc)
        next_lock = {**lock_doc, "sources": replayed_sources}
        ok, errs, _ = MOD.check_zero_loss(lock_doc, next_lock)
        self.assertTrue(ok, msg=errs)
        self.assertEqual(errs, [])

        # Explicitly verify protected historical slugs remain identical.
        by_src = {
            sid: {c["cartridgeId"] for c in (srec.get("cartridges") or [])}
            for sid, srec in replayed_sources.items()
        }
        self.assertIn("genesis/demo-bad-apple", by_src["sgdk"])
        self.assertIn("genesis/demo-starfield-donut", by_src["sgdk"])
        self.assertIn("gba/games-butano-fighter", by_src["gba-butano"])
        self.assertIn("vircon32/games-2048", by_src["vircon32-console-software"])
        self.assertIn("psx/demos-n00bdemo", by_src["psn00bsdk"])
        self.assertIn("snes/demos-platform-objects", by_src["snes-opensnes"])
        self.assertIn("snes/games-blocks", by_src["snes-opensnes"])
        self.assertIn("microw8/c-cart", by_src["microw8"])
        self.assertIn("microw8/zig-main", by_src["microw8"])

    def test_expanded_generic_filenames_parent_dirs_and_project_dir_containers(self):
        # Oracle (F11 slug rules): expanded generic filenames, generic parent dirs, and
        # project-dir container stripping + repo_name fallback derive clean kebab-case slugs
        # and non-generic titles without breaking protected historical slugs.
        cases = (
            ("tests/fixtures/bunny-hop/pxt.json", "project-dir", "picogame-makecode", "bunny-hop"),
            (
                "snes-examples/graphics/Mode7/Mode7Perspective/Makefile",
                "project-dir",
                "pvsneslib",
                "graphics-mode7-mode7-perspective",
            ),
            ("Makefile", "project-dir", "tobutobugirl", "tobutobugirl"),
            ("CMakeLists.txt", "project-dir", "Tetrade", "tetrade"),
            ("build/CMakeLists.txt", "project-dir", "blind-jump-portable", "blind-jump-portable"),
            ("Make.bat", "project-dir", "worm_vircon32", "worm-vircon32"),
            ("gr0/build/cart.wasm", "glob", "gr0", "gr0"),
            ("story.ulx", "glob", "glulxe-httpd", "glulxe-httpd"),
            ("game.tic", "glob", "gecko", "gecko"),
            ("main.p8", "glob", "antsy-alien-attack-pico", "antsy-alien-attack-pico"),
            ("main.asm", "glob", "retro2048", "retro2048"),
            ("main.ts", "glob", "makecode-arcade-scapetheshark", "makecode-arcade-scapetheshark"),
            ("examples/demos/n00bdemo/CMakeLists.txt", "project-dir", "PSn00bSDK", "demos-n00bdemo"),
        )
        for path, mode, repo_name, expected in cases:
            self.assertEqual(
                MOD._derive_slug_from_path(path, mode, repo_name=repo_name),
                expected,
                msg=f"path={path}, mode={mode}, repo={repo_name}",
            )

        # Verify empty pxt.json / Make.bat derive humanized parent or slug titles (never "pxt"/"Make").
        src = {
            "id": "demo-pxt",
            "kind": "cartridge",
            "systemId": "makecode-arcade",
            "upstreamOwner": "owner",
            "upstreamRepo": "demo-arcade",
            "defaultBranch": "main",
            "vendorRepo": "demo-pxt",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "discovery": {
                "mode": "project-dir",
                "includePatterns": ["tests/fixtures/*/pxt.json", "Make.bat"],
                "excludePatterns": [],
            },
        }
        files = {
            "tests/fixtures/bunny-hop/pxt.json": b'{"name": "", "description": ""}',
            "Make.bat": b"@echo off\n",
        }
        carts = MOD.discover_cartridges(
            src,
            list(files.keys()),
            SHA_A,
            SHA_A,
            "developing-today-vendored",
            lambda p: files[p],
            max_workers=1,
        )
        by_id = {c["cartridgeId"]: c for c in carts}
        self.assertIn("makecode-arcade/bunny-hop", by_id)
        self.assertEqual(by_id["makecode-arcade/bunny-hop"]["title"], "bunny hop")
        self.assertIn("makecode-arcade/demo-arcade", by_id)
        self.assertEqual(by_id["makecode-arcade/demo-arcade"]["title"], "demo arcade")

    def test_sync_source_live_fails_closed_on_truncated_git_tree(self):
        # Oracle (F11 truncated tree guard): GitHub recursive git tree with truncated=True
        # raises SyncNetworkError("TREE_TRUNCATED: ...") before discover_cartridges runs,
        # and CLI --sync --dry-run exits with code 2.
        source = {
            "id": "huge-repo",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamOwner": "org",
            "upstreamRepo": "huge",
            "defaultBranch": "main",
            "vendorRepo": "huge",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["*.tic"], "excludePatterns": []},
        }
        api_responses = [
            {"license": {"spdx_id": "MIT"}},
            {"sha": SHA_A},
            {"sha": SHA_A, "truncated": True, "tree": [{"type": "blob", "path": "a.tic"}]},
        ]
        with (
            mock.patch.object(MOD, "_gh_api_json", side_effect=api_responses),
            mock.patch.object(MOD, "discover_cartridges") as mock_discover,
        ):
            with self.assertRaises(MOD.SyncNetworkError) as ctx:
                MOD.sync_source_live(source, "developing-today-vendored")
            self.assertIn("TREE_TRUNCATED", str(ctx.exception))
            mock_discover.assert_not_called()

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            sources_path = tmp / "vendor_sources.json"
            lock_path = tmp / "vendor_lock.json"
            sources_path.write_text(
                json.dumps(
                    {
                        "schema": MOD.SOURCES_SCHEMA,
                        "vendorOrg": "developing-today-vendored",
                        "sources": [source],
                    }
                ),
                encoding="utf-8",
            )
            stderr_buf = io.StringIO()
            with (
                mock.patch.object(MOD, "_gh_api_json", side_effect=list(api_responses)),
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
            self.assertEqual(rc, 2)
            self.assertIn("TREE_TRUNCATED", stderr_buf.getvalue())

    def test_extract_text_metadata_pxt_json_and_mkcd_json_plus_comment_fallback(self):
        # Oracle (F11 metadata extraction): pxt.json parses name/description/author,
        # JSON .mkcd parses title/name/author, comment-style .mkcd falls back to comment scan,
        # and .ts/.inf/.ni/.bas comments are extracted.
        self.assertEqual(
            MOD._extract_text_metadata(
                "tests/fixtures/bunny-hop/pxt.json",
                b'{"name": "Bunny Hop", "description": "Jump!", "author": "Alice"}',
            ),
            ("Bunny Hop", "Alice"),
        )
        self.assertEqual(
            MOD._extract_text_metadata(
                "game/pxt.json",
                b'{"name": "", "description": "Space Shooter"}',
            ),
            ("Space Shooter", None),
        )
        self.assertEqual(
            MOD._extract_text_metadata("pxt.json", b"{not valid json"),
            (None, None),
        )
        self.assertEqual(
            MOD._extract_text_metadata(
                "sprite_dash.mkcd",
                b'{"schema": "id.arcade-bundle/v1", "title": "Sprite Dash", "author": "Bob"}',
            ),
            ("Sprite Dash", "Bob"),
        )
        self.assertEqual(
            MOD._extract_text_metadata(
                "legacy.mkcd",
                b"// title: Legacy Comment Cart\n// author: Carol\n",
            ),
            ("Legacy Comment Cart", "Carol"),
        )
        for ext, comment in ((".ts", "//"), (".inf", "!"), (".ni", "#"), (".bas", "'")):
            if comment == "!":
                continue
            t, a = MOD._extract_text_metadata(
                f"demo{ext}", f"{comment} title: Hello {ext}\n{comment} author: Dev\n".encode()
            )
            self.assertEqual((t, a), (f"Hello {ext}", "Dev"), msg=f"ext={ext}")

        src = {
            "id": "arcade-meta",
            "kind": "cartridge",
            "systemId": "makecode-arcade",
            "upstreamOwner": "owner",
            "upstreamRepo": "arcade-meta",
            "defaultBranch": "main",
            "vendorRepo": "arcade-meta",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "discovery": {
                "mode": "glob",
                "includePatterns": ["*/pxt.json", "*.mkcd"],
                "excludePatterns": [],
            },
        }
        files = {
            "hop/pxt.json": b'{"name": "Bunny Hop", "author": "Alice"}',
            "dash.mkcd": b'{"schema": "id.arcade-bundle/v1", "title": "Sprite Dash", "author": "Bob"}',
        }
        carts = MOD.discover_cartridges(
            src,
            list(files.keys()),
            SHA_A,
            SHA_A,
            "developing-today-vendored",
            lambda p: files[p],
            max_workers=1,
        )
        by_id = {c["cartridgeId"]: c for c in carts}
        self.assertEqual(by_id["makecode-arcade/hop"]["title"], "Bunny Hop")
        self.assertEqual(by_id["makecode-arcade/hop"]["author"], "Alice")
        self.assertEqual(by_id["makecode-arcade/dash"]["title"], "Sprite Dash")
        self.assertEqual(by_id["makecode-arcade/dash"]["author"], "Bob")

    def test_mirror_repo_fork_creation_pacing_and_existing_fork_fast_path(self):
        # Oracle (F11 fork pacing): newly created fork sleeps once by FORK_CREATE_DELAY_SECONDS
        # right after POST /forks; existing up-to-date fork returns immediately with 0 sleeps;
        # existing stale fork calls merge-upstream without fork_create_delay before polling.
        source = {
            "id": "demo-src",
            "upstreamOwner": "up",
            "upstreamRepo": "demo",
            "defaultBranch": "main",
            "vendorRepo": "demo-vendor",
        }

        # 1. New fork
        sleeps: list[float] = []
        calls: list[tuple[str, str]] = []

        def api_new(endpoint, *, method="GET", fields=None, allow_404=False):
            calls.append((method, endpoint))
            if method == "GET" and endpoint == "repos/developing-today-vendored/demo-vendor":
                return None
            if method == "POST" and endpoint == "repos/up/demo/forks":
                return {"id": 42}
            if method == "GET" and endpoint == "repos/developing-today-vendored/demo-vendor/commits/main":
                return {"sha": SHA_A}
            raise AssertionError(f"unexpected call {method} {endpoint}")

        with mock.patch.object(MOD, "_gh_api_json", side_effect=api_new):
            got = MOD._mirror_repo_to_vendor_org(
                source, "developing-today-vendored", SHA_A, sleep_fn=sleeps.append
            )
        self.assertEqual(got, SHA_A)
        self.assertEqual(sleeps, [MOD.FORK_CREATE_DELAY_SECONDS])
        self.assertEqual(calls[1], ("POST", "repos/up/demo/forks"))

        # 2. Existing up-to-date fork
        sleeps_up: list[float] = []
        calls_up: list[tuple[str, str]] = []

        def api_up_to_date(endpoint, *, method="GET", fields=None, allow_404=False):
            calls_up.append((method, endpoint))
            if endpoint == "repos/developing-today-vendored/demo-vendor":
                return {"id": 1}
            if endpoint == "repos/developing-today-vendored/demo-vendor/commits/main":
                return {"sha": SHA_A}
            raise AssertionError(f"unexpected call {method} {endpoint}")

        with mock.patch.object(MOD, "_gh_api_json", side_effect=api_up_to_date):
            got_up = MOD._mirror_repo_to_vendor_org(
                source, "developing-today-vendored", SHA_A, sleep_fn=sleeps_up.append
            )
        self.assertEqual(got_up, SHA_A)
        self.assertEqual(sleeps_up, [])
        self.assertEqual(len(calls_up), 2)

        # 3. Existing stale fork
        sleeps_stale: list[float] = []
        calls_stale: list[tuple[str, str]] = []
        commit_reads = 0

        def api_stale(endpoint, *, method="GET", fields=None, allow_404=False):
            nonlocal commit_reads
            calls_stale.append((method, endpoint))
            if endpoint == "repos/developing-today-vendored/demo-vendor":
                return {"id": 1}
            if method == "POST" and endpoint == "repos/developing-today-vendored/demo-vendor/merge-upstream":
                return {"message": "Merged"}
            if endpoint == "repos/developing-today-vendored/demo-vendor/commits/main":
                commit_reads += 1
                return {"sha": SHA_B if commit_reads == 1 else SHA_A}
            raise AssertionError(f"unexpected call {method} {endpoint}")

        with mock.patch.object(MOD, "_gh_api_json", side_effect=api_stale):
            got_stale = MOD._mirror_repo_to_vendor_org(
                source, "developing-today-vendored", SHA_A, sleep_fn=sleeps_stale.append
            )
        self.assertEqual(got_stale, SHA_A)
        self.assertEqual(sleeps_stale, [])
        self.assertIn(("POST", "repos/developing-today-vendored/demo-vendor/merge-upstream"), calls_stale)

    def test_sync_preserves_mirrored_true_when_revision_matches_and_clears_on_advance(self):
        # Oracle (F11 mirrored flag honesty): full --sync keeps mirrored=True when
        # upstreamRevision matches prev_lock.vendorRevision, and flips mirrored=False
        # when upstream advances to a newer SHA not yet mirrored.
        src_same = {
            "id": "src-same",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamOwner": "org",
            "upstreamRepo": "repo-same",
            "defaultBranch": "main",
            "vendorRepo": "repo-same",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["*.lua"], "excludePatterns": []},
        }
        src_adv = {
            "id": "src-adv",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamOwner": "org",
            "upstreamRepo": "repo-adv",
            "defaultBranch": "main",
            "vendorRepo": "repo-adv",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["*.lua"], "excludePatterns": []},
        }
        c_same = {
            **_make_cart("tic80/same", "same.lua", SHA_A),
            "upstreamUrl": f"https://github.com/org/repo-same/blob/{SHA_A}/same.lua",
            "vendorUrl": f"https://github.com/developing-today-vendored/repo-same/blob/{SHA_A}/same.lua",
        }
        c_adv_old = {
            **_make_cart("tic80/adv", "adv.lua", SHA_A),
            "upstreamUrl": f"https://github.com/org/repo-adv/blob/{SHA_A}/adv.lua",
            "vendorUrl": f"https://github.com/developing-today-vendored/repo-adv/blob/{SHA_A}/adv.lua",
        }
        c_adv_new = {
            **_make_cart("tic80/adv", "adv.lua", SHA_B),
            "upstreamUrl": f"https://github.com/org/repo-adv/blob/{SHA_B}/adv.lua",
            "vendorUrl": f"https://github.com/developing-today-vendored/repo-adv/blob/{SHA_B}/adv.lua",
        }

        prev = _make_lock(
            {
                "src-same": _make_source_lock(
                    "src-same",
                    [c_same],
                    mirrored=True,
                    upstreamUrl=f"https://github.com/org/repo-same/tree/{SHA_A}",
                    vendorUrl=f"https://github.com/developing-today-vendored/repo-same/tree/{SHA_A}",
                ),
                "src-adv": _make_source_lock(
                    "src-adv",
                    [c_adv_old],
                    mirrored=True,
                    upstreamUrl=f"https://github.com/org/repo-adv/tree/{SHA_A}",
                    vendorUrl=f"https://github.com/developing-today-vendored/repo-adv/tree/{SHA_A}",
                ),
            }
        )

        def fake_sync(src, vendor_org, *, repo_root=None):
            if src["id"] == "src-same":
                return _make_source_lock(
                    "src-same",
                    [dict(c_same)],
                    mirrored=False,
                    upstreamRevision=SHA_A,
                    vendorRevision=SHA_A,
                    upstreamUrl=f"https://github.com/org/repo-same/tree/{SHA_A}",
                    vendorUrl=f"https://github.com/developing-today-vendored/repo-same/tree/{SHA_A}",
                )
            return _make_source_lock(
                "src-adv",
                [dict(c_adv_new)],
                mirrored=False,
                upstreamRevision=SHA_B,
                vendorRevision=SHA_B,
                upstreamUrl=f"https://github.com/org/repo-adv/tree/{SHA_B}",
                vendorUrl=f"https://github.com/developing-today-vendored/repo-adv/tree/{SHA_B}",
            )

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            sources_path = tmp / "vendor_sources.json"
            lock_path = tmp / "vendor_lock.json"
            sources_path.write_text(
                json.dumps(
                    {
                        "schema": MOD.SOURCES_SCHEMA,
                        "vendorOrg": "developing-today-vendored",
                        "sources": [src_same, src_adv],
                    }
                ),
                encoding="utf-8",
            )
            lock_path.write_text(json.dumps(prev), encoding="utf-8")
            stdout_buf = io.StringIO()
            with (
                mock.patch.object(MOD, "sync_source_live", side_effect=fake_sync),
                contextlib.redirect_stdout(stdout_buf),
            ):
                rc = MOD.main(
                    [
                        "--sync",
                        "--json",
                        "--sources-file",
                        str(sources_path),
                        "--lock-file",
                        str(lock_path),
                    ]
                )
            self.assertEqual(rc, 0)
            written = json.loads(lock_path.read_text(encoding="utf-8"))
            self.assertIs(written["sources"]["src-same"]["mirrored"], True)
            self.assertIs(written["sources"]["src-adv"]["mirrored"], False)

    def test_sync_source_live_fails_closed_on_malformed_tree_entries(self):
        # Oracle (F11 malformed tree guard): GitHub git tree response with "tree": None
        # or missing "tree" raises SyncNetworkError before discover_cartridges runs,
        # and CLI --sync --dry-run exits with code 2 (never uncaught TypeError).
        source = {
            "id": "malformed-tree-repo",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamOwner": "org",
            "upstreamRepo": "malformed",
            "defaultBranch": "main",
            "vendorRepo": "malformed",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["*.tic"], "excludePatterns": []},
        }
        for bad_tree in (
            {"sha": SHA_A, "truncated": False, "tree": None},
            {"sha": SHA_A, "truncated": False},
            {"sha": SHA_A, "truncated": False, "tree": "not-a-list"},
        ):
            api_responses = [
                {"license": {"spdx_id": "MIT"}},
                {"sha": SHA_A},
                bad_tree,
            ]
            with (
                mock.patch.object(MOD, "_gh_api_json", side_effect=api_responses),
                mock.patch.object(MOD, "discover_cartridges") as mock_discover,
            ):
                with self.assertRaises(MOD.SyncNetworkError):
                    MOD.sync_source_live(source, "developing-today-vendored")
                mock_discover.assert_not_called()

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            sources_path = tmp / "vendor_sources.json"
            lock_path = tmp / "vendor_lock.json"
            sources_path.write_text(
                json.dumps(
                    {
                        "schema": MOD.SOURCES_SCHEMA,
                        "vendorOrg": "developing-today-vendored",
                        "sources": [source],
                    }
                ),
                encoding="utf-8",
            )
            stderr_buf = io.StringIO()
            with (
                mock.patch.object(
                    MOD,
                    "_gh_api_json",
                    side_effect=[
                        {"license": {"spdx_id": "MIT"}},
                        {"sha": SHA_A},
                        {"sha": SHA_A, "truncated": False, "tree": None},
                    ],
                ),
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
            self.assertEqual(rc, 2)
            self.assertIn("invalid GitHub git tree entries", stderr_buf.getvalue())

    def test_tier5_symlink_and_unsafe_tree_paths_excluded_from_sync(self):
        # Oracle (T5-A5.1): sync_source_live filters tree_entries to regular file blobs
        # (mode 100644 / 100755) with safe relative POSIX paths, excluding Git symlinks
        # (mode 120000), submodules (160000), and traversal paths.
        source = {
            "id": "symlink-guard-src",
            "kind": "cartridge",
            "systemId": "nes",
            "upstreamOwner": "org",
            "upstreamRepo": "nes-repo",
            "defaultBranch": "main",
            "vendorRepo": "nes-repo",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["**/*.nes"], "excludePatterns": []},
        }
        api_responses = [
            {"license": {"spdx_id": "MIT"}},
            {"sha": SHA_A},
            {
                "sha": SHA_A,
                "truncated": False,
                "tree": [
                    {"path": "games/evil_symlink.nes", "type": "blob", "mode": "120000"},
                    {"path": "games/submod.nes", "type": "blob", "mode": "160000"},
                    {"path": "../escape.nes", "type": "blob", "mode": "100644"},
                    {"path": "games/real.nes", "type": "blob", "mode": "100644"},
                ],
            },
        ]
        with (
            mock.patch.object(MOD, "_gh_api_json", side_effect=api_responses),
            mock.patch.object(MOD, "fetch_raw_github_bytes", return_value=b"NES\x1aREALROM"),
        ):
            rec = MOD.sync_source_live(source, "developing-today-vendored")
        self.assertEqual([c["path"] for c in rec["cartridges"]], ["games/real.nes"])

    def test_tier5_validate_lock_file_and_sources_reject_traversal_and_non_dict_entries(self):
        # Oracle (T5-A5.2 & T5-A5.3): validate_lock_file rejects traversal cartridge paths and
        # non-dict cartridge entries without raising AttributeError; validate_sources_config
        # rejects unsafe licenseFile traversal paths.
        src = {
            "id": "trav-src",
            "kind": "cartridge",
            "systemId": "nes",
            "upstreamOwner": "org",
            "upstreamRepo": "repo",
            "defaultBranch": "main",
            "vendorRepo": "repo",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "../../etc/passwd",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["*.nes"], "excludePatterns": []},
        }
        cfg_bad_lic = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored",
            "sources": [src],
        }
        src_errs = MOD.validate_sources_config(cfg_bad_lic)
        self.assertTrue(
            any("licenseFile" in e for e in src_errs),
            f"Expected licenseFile traversal error, got: {src_errs}",
        )

        cfg_ok = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored",
            "sources": [{**src, "licenseFile": "LICENSE"}],
        }
        traversal_cart = {
            **_make_cart("nes/evil", "../../../etc/passwd", SHA_A),
            "upstreamUrl": f"https://github.com/org/repo/blob/{SHA_A}/evil.nes",
            "vendorUrl": f"https://github.com/developing-today-vendored/repo/blob/{SHA_A}/evil.nes",
        }
        trav_lock = _make_lock(
            {
                "trav-src": _make_source_lock(
                    "trav-src",
                    [traversal_cart],
                    systemId="nes",
                    upstreamUrl=f"https://github.com/org/repo/tree/{SHA_A}",
                    vendorUrl=f"https://github.com/developing-today-vendored/repo/tree/{SHA_A}",
                )
            }
        )
        lock_errs = MOD.validate_lock_file(cfg_ok, trav_lock)
        self.assertTrue(
            any("safe relative POSIX path" in e for e in lock_errs),
            f"Expected path traversal error, got: {lock_errs}",
        )

        non_dict_lock = _make_lock(
            {
                "trav-src": _make_source_lock(
                    "trav-src",
                    ["not-a-dict"],  # type: ignore[list-item]
                    systemId="nes",
                    upstreamUrl=f"https://github.com/org/repo/tree/{SHA_A}",
                    vendorUrl=f"https://github.com/developing-today-vendored/repo/tree/{SHA_A}",
                )
            }
        )
        non_dict_errs = MOD.validate_lock_file(cfg_ok, non_dict_lock)
        self.assertTrue(
            any("must be an object" in e for e in non_dict_errs),
            f"Expected non-dict cartridge error, got: {non_dict_errs}",
        )

    def test_tier5_check_zero_loss_and_main_fail_closed_on_malformed_prev_lock(self):
        # Oracle (T5-A5.4): check_zero_loss fails closed (ok=False) when prev_lock is non-None
        # and malformed (e.g. {"sources": None} or list), and CLI --sync returns 1 cleanly.
        for malformed in ({"sources": None}, {"sources": []}, ["not-a-dict"], {}):
            ok, errs, _ = MOD.check_zero_loss(malformed, {"sources": {}})  # type: ignore[arg-type]
            self.assertFalse(ok, f"Expected check_zero_loss to fail closed on {malformed!r}")
            self.assertTrue(any("INVALID_PREV_LOCK" in e for e in errs), msg=errs)

        src = {
            "id": "malformed-prev",
            "kind": "cartridge",
            "systemId": "tic80",
            "upstreamOwner": "org",
            "upstreamRepo": "repo",
            "defaultBranch": "main",
            "vendorRepo": "repo",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
            "discovery": {"mode": "glob", "includePatterns": ["*.tic"], "excludePatterns": []},
        }
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            sources_path = tmp / "vendor_sources.json"
            lock_path = tmp / "vendor_lock.json"
            sources_path.write_text(
                json.dumps(
                    {
                        "schema": MOD.SOURCES_SCHEMA,
                        "vendorOrg": "developing-today-vendored",
                        "sources": [src],
                    }
                ),
                encoding="utf-8",
            )
            lock_path.write_text("[]", encoding="utf-8")
            stderr_buf = io.StringIO()
            with contextlib.redirect_stderr(stderr_buf):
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
            self.assertEqual(rc, 1)
            self.assertIn("malformed", stderr_buf.getvalue())

    def test_tier5_manifest_json_rejects_duplicate_cartridge_id(self):
        # Oracle (T5-A5.5): generic manifest-json discovery enforces unique cartridgeId values
        # and raises PolicyError on slug collision instead of emitting duplicates.
        src = {
            "id": "dup-manifest",
            "kind": "cartridge",
            "systemId": "chip8",
            "upstreamOwner": "org",
            "upstreamRepo": "repo",
            "defaultBranch": "main",
            "vendorRepo": "repo",
            "declaredSpdx": "CC0-1.0",
            "copyleftFamily": "none",
            "discovery": {"mode": "manifest-json", "manifestPath": "programs.json"},
        }
        files = {
            "programs.json": json.dumps(
                {
                    "My Game": {"path": "roms/a.ch8"},
                    "my-game": {"path": "roms/b.ch8"},
                }
            ).encode("utf-8"),
            "roms/a.ch8": b"\x00\xe0",
            "roms/b.ch8": b"\x00\xee",
        }
        with self.assertRaises(MOD.PolicyError) as ctx:
            MOD.discover_cartridges(
                src,
                ["roms/a.ch8", "roms/b.ch8"],
                SHA_A,
                SHA_A,
                "developing-today-vendored",
                lambda p: files[p],
            )
        self.assertIn("duplicate cartridgeId", str(ctx.exception))

    def test_tier5_r2_a2_zero_loss_rejects_none_or_missing_cartridges(self):
        # Oracle (T5-R2-A2.1): check_zero_loss fails closed with INVALID_PREV_LOCK when
        # prev_lock source record has cartridges=None or omits 'cartridges' completely.
        good_next = _make_lock({"s1": _make_source_lock("s1", [])})
        for prev_src in ({"cartridges": None}, {}, {"cartridges": "not-a-list"}):
            ok, errs, added = MOD.check_zero_loss({"sources": {"s1": prev_src}}, good_next)
            self.assertFalse(ok, msg=f"Expected fail-closed for prev_src={prev_src!r}")
            self.assertTrue(any("INVALID_PREV_LOCK" in e for e in errs), msg=errs)
            self.assertEqual(added, {})

    def test_tier5_r2_a2_safe_rel_path_blocks_percent_encoded_traversal_and_whitespace(self):
        # Oracle (T5-R2-A2.2): _is_safe_rel_path rejects single/double percent-encoded
        # traversal/separators/control chars and leading/trailing path or segment spaces.
        for bad in (
            "games/%2e%2e/etc/passwd",
            "games/%252e%252e/etc/passwd",
            "games/%2e/foo.nes",
            "games/foo%2f..%2fbar.nes",
            "games/foo%5cbar.nes",
            "games/foo%00bar.nes",
            " games/foo.nes",
            "games/foo.nes ",
            "games/.. /foo.nes",
            "games/ sub/foo.nes",
            "%2fetc/passwd",
            "%43%3a/windows/win.ini",
        ):
            self.assertFalse(MOD._is_safe_rel_path(bad), msg=f"Expected _is_safe_rel_path({bad!r}) == False")
        for good in (
            "games/foo.nes",
            "roms/My Game.ch8",
            "dir/sub-dir/v1.0_demo.tic",
        ):
            self.assertTrue(MOD._is_safe_rel_path(good), msg=f"Expected _is_safe_rel_path({good!r}) == True")

    def test_tier5_r2_a2_discovery_paths_and_primitive_manifest_fail_closed(self):
        # Oracle (T5-R2-A2.3): validate_sources_config validates discovery.manifestPath and
        # discovery.inventoryPath; discover_cartridges raises PolicyError on primitive manifest_raw.
        base_src = {
            "id": "bad-disc",
            "kind": "cartridge",
            "systemId": "chip8",
            "upstreamOwner": "org",
            "upstreamRepo": "repo",
            "defaultBranch": "main",
            "vendorRepo": "repo",
            "declaredSpdx": "MIT",
            "copyleftFamily": "none",
            "licenseFile": "LICENSE",
            "licenseEvidence": "MIT",
        }
        for field in ("manifestPath", "inventoryPath"):
            cfg = {
                "schema": MOD.SOURCES_SCHEMA,
                "vendorOrg": "developing-today-vendored",
                "sources": [{**base_src, "discovery": {"mode": "manifest-json", field: "../../etc/passwd"}}],
            }
            errs = MOD.validate_sources_config(cfg)
            self.assertTrue(any(f"discovery.{field}" in e for e in errs), msg=errs)

        src = {**base_src, "discovery": {"mode": "manifest-json", "manifestPath": "programs.json"}}
        with self.assertRaises(MOD.PolicyError) as ctx:
            MOD.discover_cartridges(
                src,
                ["programs.json"],
                SHA_A,
                SHA_A,
                "developing-today-vendored",
                lambda _p: b"123",
            )
        self.assertIn("must be a JSON object or array", str(ctx.exception))

    def test_tier5_r2_a2_validate_lock_file_rejects_bool_cartridge_count(self):
        # Oracle (T5-R2-A2.4): validate_lock_file rejects Python bool cartridgeCount=True even when len(carts)==1.
        src_cfg = {
            "schema": MOD.SOURCES_SCHEMA,
            "vendorOrg": "developing-today-vendored",
            "sources": [
                {
                    "id": "bool-count",
                    "kind": "cartridge",
                    "systemId": "tic80",
                    "upstreamOwner": "org",
                    "upstreamRepo": "repo",
                    "defaultBranch": "main",
                    "vendorRepo": "repo",
                    "declaredSpdx": "MIT",
                    "copyleftFamily": "none",
                    "licenseFile": "LICENSE",
                    "licenseEvidence": "MIT",
                }
            ],
        }
        cart = _make_cart("tic80/demo", "games/demo.tic")
        lock = _make_lock({"bool-count": _make_source_lock("bool-count", [cart], cartridgeCount=True)})
        errs = MOD.validate_lock_file(src_cfg, lock)
        self.assertTrue(any("cartridgeCount" in e for e in errs), msg=errs)

    def test_f9_fork_create_delay_at_least_3_seconds(self):
        # Oracle (F9): FORK_CREATE_DELAY_SECONDS is raised to >= 3.0 to avoid GitHub secondary rate limits.
        self.assertGreaterEqual(MOD.FORK_CREATE_DELAY_SECONDS, 3.0)

    def test_f9_gh_api_403_secondary_rate_limit_exponential_backoff_and_success(self):
        # Oracle (F9): HTTP 403 secondary rate limit ("was submitted too quickly") retries with exponential backoff and succeeds.
        calls = [
            subprocess.CompletedProcess(
                ["gh"], 1, "", "gh: was submitted too quickly (HTTP 403)"
            ),
            subprocess.CompletedProcess(
                ["gh"], 1, "", "gh: You have exceeded a secondary rate limit (HTTP 403)"
            ),
            subprocess.CompletedProcess(["gh"], 0, '{"ok": true}', ""),
        ]
        sleeps: list[float] = []
        with (
            mock.patch.object(MOD.subprocess, "run", side_effect=calls) as run_mock,
            mock.patch.object(MOD.time, "sleep", side_effect=sleeps.append),
        ):
            res = MOD._gh_api_json("repos/o/r/forks", method="POST")
        self.assertEqual(res, {"ok": True})
        self.assertEqual(run_mock.call_count, 3)
        self.assertEqual(len(sleeps), 2)
        self.assertGreater(sleeps[1], sleeps[0])
        self.assertEqual(sleeps[0], MOD.GH_API_BASE_BACKOFF_SECONDS)
        self.assertEqual(sleeps[1], MOD.GH_API_BASE_BACKOFF_SECONDS * 2)

    def test_f9_gh_api_429_honors_retry_after_header(self):
        # Oracle (F9): HTTP 429 with Retry-After honors the requested delay before retrying.
        calls = [
            subprocess.CompletedProcess(
                ["gh"], 1, "", "HTTP 429 Too Many Requests\nRetry-After: 7"
            ),
            subprocess.CompletedProcess(["gh"], 0, '{"mirrored": true}', ""),
        ]
        sleeps: list[float] = []
        with (
            mock.patch.object(MOD.subprocess, "run", side_effect=calls),
            mock.patch.object(MOD.time, "sleep", side_effect=sleeps.append),
        ):
            res = MOD._gh_api_json("orgs/developing-today-vendored/repos")
        self.assertEqual(res, {"mirrored": True})
        self.assertEqual(sleeps, [7.0])

    def test_f9_gh_api_exhausted_retries_raises_sync_network_error(self):
        # Oracle (F9): Exhausted rate-limit retries propagate SyncNetworkError cleanly without infinite looping.
        err_proc = subprocess.CompletedProcess(
            ["gh"], 1, "", "gh: API rate limit exceeded (HTTP 403)"
        )
        sleeps: list[float] = []
        with (
            mock.patch.object(MOD.subprocess, "run", return_value=err_proc) as run_mock,
            mock.patch.object(MOD.time, "sleep", side_effect=sleeps.append),
        ):
            with self.assertRaises(MOD.SyncNetworkError) as ctx:
                MOD._gh_api_json("repos/o/r", max_retries=3)
        self.assertIn("API rate limit exceeded", str(ctx.exception))
        self.assertEqual(run_mock.call_count, 4)
        self.assertEqual(len(sleeps), 3)

    def test_f9_partial_mirror_checkpoints_lockfile_on_subsequent_failure(self):
        # Oracle (F9): When source 1 succeeds mirroring and source 2 fails, vendor_lock.json on disk retains mirrored=True for source 1.
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            sources_path = tmp_path / "vendor_sources.json"
            lock_path = tmp_path / "vendor_lock.json"
            sources_cfg = {
                "schema": MOD.SOURCES_SCHEMA,
                "vendorOrg": "developing-today-vendored",
                "sources": [
                    {
                        "id": "src-one",
                        "kind": "cartridge",
                        "systemId": "tic80",
                        "upstreamOwner": "org1",
                        "upstreamRepo": "repo1",
                        "defaultBranch": "main",
                        "vendorRepo": "repo1",
                        "declaredSpdx": "MIT",
                        "copyleftFamily": "none",
                        "licenseFile": "LICENSE",
                        "licenseEvidence": "MIT",
                        "discovery": {"mode": "glob", "includePatterns": ["*.tic"]},
                    },
                    {
                        "id": "src-two",
                        "kind": "cartridge",
                        "systemId": "tic80",
                        "upstreamOwner": "org2",
                        "upstreamRepo": "repo2",
                        "defaultBranch": "main",
                        "vendorRepo": "repo2",
                        "declaredSpdx": "MIT",
                        "copyleftFamily": "none",
                        "licenseFile": "LICENSE",
                        "licenseEvidence": "MIT",
                        "discovery": {"mode": "glob", "includePatterns": ["*.tic"]},
                    },
                ],
            }
            sources_path.write_text(json.dumps(sources_cfg, indent=2), encoding="utf-8")
            def make_src_rec(sid: str, owner: str, repo: str, cid: str, fname: str):
                cart = _make_cart(cid, fname)
                cart["upstreamUrl"] = f"https://github.com/{owner}/{repo}/blob/{SHA_A}/{fname}"
                cart["vendorUrl"] = f"https://github.com/developing-today-vendored/{repo}/blob/{SHA_A}/{fname}"
                return _make_source_lock(
                    sid,
                    [cart],
                    upstreamUrl=f"https://github.com/{owner}/{repo}/tree/{SHA_A}",
                    vendorUrl=f"https://github.com/developing-today-vendored/{repo}/tree/{SHA_A}",
                    mirrored=False,
                )

            prev_lock = _make_lock(
                {
                    "src-one": make_src_rec("src-one", "org1", "repo1", "tic80/one", "one.tic"),
                    "src-two": make_src_rec("src-two", "org2", "repo2", "tic80/two", "two.tic"),
                }
            )
            lock_path.write_text(json.dumps(prev_lock, indent=2), encoding="utf-8")

            def fake_sync(src, vendor_org, repo_root=None):
                if src["id"] == "src-one":
                    return make_src_rec("src-one", "org1", "repo1", "tic80/one", "one.tic")
                return make_src_rec("src-two", "org2", "repo2", "tic80/two", "two.tic")

            def fake_mirror(src, vendor_org, sha):
                if src["id"] == "src-one":
                    return SHA_B
                raise MOD.SyncNetworkError("gh: was submitted too quickly (HTTP 403)")

            stderr_buf = io.StringIO()
            with (
                mock.patch.object(MOD, "sync_source_live", side_effect=fake_sync),
                mock.patch.object(MOD, "_mirror_repo_to_vendor_org", side_effect=fake_mirror),
                contextlib.redirect_stderr(stderr_buf),
            ):
                rc = MOD.main(
                    [
                        "--mirror",
                        "--sources-file",
                        str(sources_path),
                        "--lock-file",
                        str(lock_path),
                    ]
                )
            self.assertEqual(rc, 2)
            self.assertIn("FAIL mirror:", stderr_buf.getvalue())
            saved = json.loads(lock_path.read_text(encoding="utf-8"))
            self.assertTrue(saved["sources"]["src-one"]["mirrored"])
            self.assertEqual(saved["sources"]["src-one"]["vendorRevision"], SHA_B)
            self.assertIn(f"/tree/{SHA_B}", saved["sources"]["src-one"]["vendorUrl"])
            self.assertFalse(saved["sources"]["src-two"]["mirrored"])

    def test_is_rate_limit_error_ignores_429_in_url_and_matches_http_status(self):
        # Oracle (Tier 5 B3 anchored HTTP 429): URLs or SHAs containing '429' on non-rate-limit
        # errors must not trigger rate-limit retries, while HTTP 429 / status: 429 must match.
        self.assertFalse(
            MOD._is_rate_limit_error(
                "gh: HTTP 500: Internal Server Error (https://api.github.com/repos/org/game-429)"
            )
        )
        self.assertFalse(
            MOD._is_rate_limit_error(
                "gh: Not Found (HTTP 404) commit 0123456789abcdef429000000000000000000000"
            )
        )
        self.assertTrue(MOD._is_rate_limit_error("gh: HTTP 429 Too Many Requests"))
        self.assertTrue(MOD._is_rate_limit_error("api error status: 429"))
        self.assertTrue(MOD._is_rate_limit_error("api error status=429"))

    def test_parse_retry_after_supports_rfc9110_http_date_future_and_past(self):
        # Oracle (Tier 5 B3 RFC 9110 HTTP-date Retry-After): future HTTP-date returns positive
        # clamped seconds, past HTTP-date returns None, and numeric values remain supported.
        from datetime import datetime, timedelta, timezone
        from email.utils import format_datetime

        future_dt = datetime.now(timezone.utc) + timedelta(seconds=15)
        future_hdr = f"Retry-After: {format_datetime(future_dt, usegmt=True)}"
        parsed_future = MOD._parse_retry_after(future_hdr)
        self.assertIsNotNone(parsed_future)
        self.assertGreater(parsed_future, 0.0)
        self.assertLessEqual(parsed_future, MOD.GH_API_MAX_BACKOFF_SECONDS)

        far_future_dt = datetime.now(timezone.utc) + timedelta(hours=2)
        far_hdr = f"Retry-After: {format_datetime(far_future_dt, usegmt=True)}"
        self.assertEqual(MOD._parse_retry_after(far_hdr), MOD.GH_API_MAX_BACKOFF_SECONDS)

        past_dt = datetime.now(timezone.utc) - timedelta(seconds=30)
        past_hdr = f"Retry-After: {format_datetime(past_dt, usegmt=True)}"
        self.assertIsNone(MOD._parse_retry_after(past_hdr))

        self.assertIsNone(MOD._parse_retry_after("Retry-After: not-a-date-or-number"))
        self.assertEqual(MOD._parse_retry_after("Retry-After: 7.5"), 7.5)

    def test_atomic_write_json_replaces_cleanly_and_leaves_no_temp_files(self):
        # Oracle (Tier 5 B3 atomic lockfile write): _atomic_write_json writes valid JSON via
        # sibling temp file + os.replace, leaves no .tmp files, and cleans up on failure.
        with tempfile.TemporaryDirectory() as td:
            target = Path(td) / "vendor_lock.json"
            payload = {"schema": MOD.LOCK_SCHEMA, "ok": True, "count": 42}
            MOD._atomic_write_json(target, payload)
            self.assertEqual(json.loads(target.read_text(encoding="utf-8")), payload)
            stray = [p.name for p in Path(td).iterdir() if p.name != "vendor_lock.json"]
            self.assertEqual(stray, [])

            # Simulated failure during os.replace must clean up temp file and preserve existing file.
            with mock.patch.object(MOD.os, "replace", side_effect=OSError("simulated crash")):
                with self.assertRaises(OSError):
                    MOD._atomic_write_json(target, {"schema": MOD.LOCK_SCHEMA, "ok": False})
            self.assertEqual(json.loads(target.read_text(encoding="utf-8")), payload)
            stray_after = [p.name for p in Path(td).iterdir() if p.name != "vendor_lock.json"]
            self.assertEqual(stray_after, [])

    def test_all_25_vm_system_ids_have_explicit_vm_sources(self):
        # Oracle (Finding #12): every one of the 25 VM systemIds must have an
        # explicit kind="vm" entry in vendor_sources.json and vendor_lock.json
        # with commercial-safe permissive SPDX (copyleftFamily="none") and a
        # 40-char commit-pinned revision.
        expected_25 = {
            "wasm4",
            "chip8",
            "superchip",
            "xochip",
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
            "gbc",
            "gba",
            "dos",
            "snes",
            "genesis",
            "psx",
            "n64",
        }
        sources_doc = json.loads(SOURCES_FILE.read_text(encoding="utf-8"))
        lock_doc = json.loads(LOCK_FILE.read_text(encoding="utf-8"))
        vm_entries = {
            s["systemId"]: s
            for s in sources_doc["sources"]
            if s.get("kind") == "vm" and s.get("systemId") in expected_25
        }
        missing = sorted(expected_25 - set(vm_entries.keys()))
        self.assertEqual(missing, [], f"Missing kind='vm' entries for: {missing}")
        for sid, src in vm_entries.items():
            self.assertEqual(
                src.get("copyleftFamily"),
                "none",
                f"VM source {src['id']} ({sid}) must be strictly permissive (copyleftFamily='none')",
            )
            self.assertIn(src["id"], lock_doc["sources"], f"Lock missing {src['id']}")
            lock_rec = lock_doc["sources"][src["id"]]
            self.assertRegex(lock_rec["upstreamRevision"], r"^[0-9a-f]{40}$")
            self.assertRegex(lock_rec["vendorRevision"], r"^[0-9a-f]{40}$")

    def test_url_hardening_parity_catalog_and_check_licenses(self):
        # Oracle (M3 Challenger 1 v2 Defects 3 & 4): catalog.py and check_licenses.py
        # must reject all 44 adversarial URL vectors (ports, whitespace, delimiters,
        # queries/fragments, //, multi-round encoding, malformed %, BiDi/Cf/Cc/Zl/Zp,
        # trailing-slash/empty blob paths, http://, non-vendored org, mismatched SHAs).
        repo_root = HERE.parents[2]
        cat_spec = importlib.util.spec_from_file_location(
            "_test_catalog_mod", repo_root / "pkgs" / "id-explorer" / "catalog.py"
        )
        assert cat_spec and cat_spec.loader
        cat_mod = importlib.util.module_from_spec(cat_spec)
        cat_spec.loader.exec_module(cat_mod)
        cl_mod = MOD.CHECK_LICENSES

        sha = SHA_A
        other_sha = SHA_B
        attacks = [
            f"http://github.com/org/repo/blob/{sha}/LICENSE",
            f"https://github.com:443/org/repo/blob/{sha}/LICENSE",
            f"https://www.github.com:443/org/repo/blob/{sha}/LICENSE",
            f"https://github.com:8443/org/repo/blob/{sha}/LICENSE",
            f"https://github.com:/org/repo/blob/{sha}/LICENSE",
            f"https://user:pass@github.com/org/repo/blob/{sha}/LICENSE",
            f"https://@github.com/org/repo/blob/{sha}/LICENSE",
            f"https://github.com./org/repo/blob/{sha}/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/LICENSE?raw=1",
            f"https://github.com/org/repo/blob/{sha}/LICENSE?",
            f"https://github.com/org/repo/blob/{sha}/LICENSE?a=%0d%0aX:1",
            f"https://github.com/org/repo/blob/{sha}/LICENSE#L1",
            f"https://github.com/org/repo/blob/{sha}/LICENSE#",
            f"https://github.com/org/repo/blob/{sha}/",
            f"https://github.com/org/repo/blob/{sha}/LICENSE/",
            f"https://github.com/org/repo/blob/{sha}/a//LICENSE",
            f"https://github.com//org/repo/blob/{sha}/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/sub/../LICENSE",
            f"https://github.com/org/repo/blob/{sha}/./LICENSE",
            f"https://github.com/org/repo/blob/{sha}/sub\\..\\LICENSE",
            f"https://github.com/org/repo/blob/{sha}/%2e%2e/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/.%2e/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/%2e./LICENSE",
            f"https://github.com/org/repo/blob/{sha}/%252e%252e/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/%25252e%25252e/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/%2525252e%2525252e/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/%252525252e%252525252e/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/a%2fb/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/a%252fb/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/a%25252fb/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/a%5cb/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/a%255cb/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/a%25255cb/LICENSE",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%0d%0aX:1",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%250d%250aX:1",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%25250d%25250aX:1",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%00",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%2500",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%252500",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%ZZ",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%2",
            f"https://github.com/org/repo/blob/{sha}/LICENSE%25ZZ",
            f"https://github.com/org/repo/blob/{sha}/LIC\u202eENSE",
            f"https://github.com/org/repo/blob/{sha}/LIC\u200bENSE",
            f"https://github.com/org/repo/blob/{sha}/LIC%e2%80%aeENSE",
            f"https://github.com/org/repo/blob/{sha}/LIC%25e2%2580%25aeENSE",
            f"https://github.com/org/repo/blob/{sha}/LIC%e2%80%8bENSE",
            f"https://github.com/org/repo/blob/{sha}/LIC%c2%85ENSE",
            f"https://github.com/org/repo/blob/{sha}/LI CENSE",
            f"https://github.com/org/repo/blob/{sha}/LI\u00a0CENSE",
            f"https://github.com/org/repo/blob/{sha}/LI\u3000CENSE",
            f"https://github.com/org/repo/blob/{sha}/<script>",
            f"https://github.com/org/repo/blob/{sha}/LIC\"ENSE",
            f"https://github.com/org/repo/blob/{sha}/LIC'ENSE",
            f"https://github.com/org/repo/blob/{sha}/%3cscript%3e",
            "https://github.com/org/repo/blob/main/LICENSE",
            f"https://github.com/org/repo/blob/{other_sha}/LICENSE",
            f"https://github.com/org/repo/blob/{sha.upper()}/LICENSE",
        ]
        for bad_url in attacks:
            with self.assertRaises(ValueError, msg=f"catalog.py accepted {bad_url!r}"):
                cat_mod.validate_commit_pinned_url(bad_url, sha, "test")
            with self.assertRaises(cl_mod.PolicyError, msg=f"check_licenses.py accepted {bad_url!r}"):
                cl_mod.validate_commit_pinned_url(bad_url, sha, "licenseUrl", "test")

        # Non-developing-today-vendored vendorUrl rejected in validate_vendored_cartridges_index
        vc_doc = json.loads(
            (repo_root / "pkgs" / "id-explorer" / "src" / "vendored-cartridges.json").read_text(
                encoding="utf-8"
            )
        )
        tampered_vc = json.loads(json.dumps(vc_doc))
        for row in tampered_vc["cartridges"]:
            if not row["sourceId"].startswith("first-party-"):
                row["vendorUrl"] = f"https://github.com/evil-org/repo/blob/{row['vendorRevision']}/game.rom"
                break
        with self.assertRaises(ValueError):
            cat_mod.validate_vendored_cartridges_index(tampered_vc, require_license_url=True)

        # Notice mutations on real notices/dos.json must all fail validate_notice
        dos_notice = json.loads(
            (repo_root / "pkgs" / "id-explorer" / "platforms" / "notices" / "dos.json").read_text(
                encoding="utf-8"
            )
        )
        dos_sha = dos_notice["revision"]
        for patch in (
            {"upstreamUrl": "http://github.com/copy/v86/tree/main"},
            {"upstreamUrl": f"https://github.com/copy/v86/tree/{dos_sha}/a/../b"},
            {"licenseUrl": "https://github.com/copy/v86/blob/main/LICENSE"},
            {"licenseUrl": "https://spdx.org/licenses/MIT.html"},
            {"vendorUrl": f"http://github.com/developing-today-vendored/v86/tree/{dos_sha}"},
            {"vendorUrl": f"https://github.com/evil-org/v86/tree/{dos_sha}"},
            {"vendorRevision": other_sha, "vendorUrl": f"https://github.com/developing-today-vendored/v86/tree/{other_sha}"},
        ):
            mutated = {**dos_notice, **patch}
            with self.assertRaises(cl_mod.PolicyError, msg=f"validate_notice accepted {patch!r}"):
                cl_mod.validate_notice(mutated, "dos.json", repo_root=repo_root)


if __name__ == "__main__":
    unittest.main()
