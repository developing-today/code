#!/usr/bin/env python3
"""Unit tests for pkgs/id/scripts/generate_ram_watch_descriptors.py."""

from __future__ import annotations

import hashlib
import importlib.util
import json
import re
import subprocess
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
SCRIPT_PATH = Path(__file__).resolve().parent / "generate_ram_watch_descriptors.py"
OUT_PATH = (
    REPO_ROOT
    / "pkgs"
    / "id-explorer"
    / "platforms"
    / "ram-watch"
    / "descriptors-vendored-generated.mjs"
)
VENDORED_JSON_PATH = (
    REPO_ROOT / "pkgs" / "id-explorer" / "src" / "vendored-cartridges.json"
)
CHIP8_ROMS_DIR = REPO_ROOT / "pkgs" / "id" / "apps" / "chip8" / "cartridges" / "roms"
STARTERS_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "starter-cartridges"


def _load_generator():
    spec = importlib.util.spec_from_file_location("generate_ram_watch_descriptors", SCRIPT_PATH)
    assert spec and spec.loader
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class GenerateRamWatchDescriptorsTest(unittest.TestCase):
    def test_cli_argument_contract_3352_rejects_bad_args_with_exit_2(self) -> None:
        before_bytes = OUT_PATH.read_bytes()
        bad_cases = [
            ([], "--write --check"),
            (["--json"], "--write --check"),
            (["--bogus-flag"], "--bogus-flag"),
            (["--unknown-flag"], "--unknown-flag"),
            (["stray-positional"], "stray-positional"),
            (["--check", "stray-positional"], "stray-positional"),
            (["-x"], "-x"),
            (["-hh"], "-hh"),
            (["-hhh"], "-hhh"),
            (["--check", "-hh"], "-hh"),
            (["--ch"], "--ch"),
            (["--", "stray"], "stray"),
            (["--check", "--"], "--"),
            (["--write", "--check"], "not allowed with argument"),
            (["--write=1"], "--write=1"),
            (["--write=true"], "--write=true"),
            (["--check=true"], "--check=true"),
            (["--check=1"], "--check=1"),
            (["--json=true"], "--json=true"),
            (["--bogus=1"], "--bogus=1"),
            (["--help=1"], "--help=1"),
            (["-h=1"], "-h=1"),
            (["--help", "--bogus"], "--bogus"),
            (["--bogus", "--help"], "--bogus"),
            (["-h", "--bogus"], "--bogus"),
            (["--bogus", "-h"], "--bogus"),
            (["--help", "stray"], "stray"),
            (["--help", "--write", "--check"], "not allowed with argument"),
            (["--write", "--check", "--help"], "not allowed with argument"),
            (["--help", "--"], "--"),
            (["--", "--help"], "--help"),
        ]
        for args, expected_stderr_token in bad_cases:
            proc = subprocess.run(
                [sys.executable, "-I", str(SCRIPT_PATH), *args],
                cwd=str(REPO_ROOT),
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                proc.returncode,
                2,
                f"Expected exit code 2 for args={args!r}, got {proc.returncode} stderr={proc.stderr!r}",
            )
            self.assertEqual(
                proc.stdout,
                "",
                f"Expected empty stdout for invalid args={args!r}, got {proc.stdout!r}",
            )
            self.assertIn(
                expected_stderr_token,
                proc.stderr,
                f"Expected stderr to name {expected_stderr_token!r} for args={args!r}, got stderr={proc.stderr!r}",
            )

        for help_flag in ("--help", "-h"):
            help_proc = subprocess.run(
                [sys.executable, "-I", str(SCRIPT_PATH), help_flag],
                cwd=str(REPO_ROOT),
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(help_proc.returncode, 0, msg=f"{help_flag} stderr={help_proc.stderr!r}")
            self.assertEqual(help_proc.stderr, "")
            self.assertIn("--check", help_proc.stdout)
            self.assertIn("--write", help_proc.stdout)

        # Zero file writes on all rejected invocations
        self.assertEqual(OUT_PATH.read_bytes(), before_bytes)

    def test_check_mode_and_determinism(self) -> None:
        proc = subprocess.run(
            [sys.executable, "-I", str(SCRIPT_PATH), "--check", "--json"],
            cwd=str(REPO_ROOT),
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr or proc.stdout)
        payload = json.loads(proc.stdout)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["mode"], "check")
        summary = payload["summary"]
        self.assertGreaterEqual(summary["generatedDescriptors"], 300)

        # Second build produces byte-identical ESM output
        gen = _load_generator()
        d1, s1 = gen.build_descriptors(REPO_ROOT)
        d2, s2 = gen.build_descriptors(REPO_ROOT)
        self.assertEqual(d1, d2)
        self.assertEqual(s1, s2)
        self.assertEqual(gen.render_module(d1), OUT_PATH.read_text(encoding="utf-8"))

    def test_authenticity_no_duplicates_and_workerd_portability(self) -> None:
        gen = _load_generator()
        descriptors, summary = gen.build_descriptors(REPO_ROOT)

        # Collect all authentic cryptographic SHA-256 digests from vendored-cartridges.json + local ROMs
        vc = json.loads(VENDORED_JSON_PATH.read_text(encoding="utf-8"))
        carts = vc if isinstance(vc, list) else vc.get("cartridges", [])
        authentic_sys_sha: set[tuple[str, str]] = {
            (str(c["systemId"]), str(c["sha256"]).lower()) for c in carts
        }
        for rom in CHIP8_ROMS_DIR.glob("*.ch8"):
            sha = hashlib.sha256(rom.read_bytes()).hexdigest()
            for sid in ("chip8", "superchip", "xochip"):
                authentic_sys_sha.add((sid, sha))
        for uw8 in (STARTERS_DIR / "microw8").glob("*.uw8"):
            authentic_sys_sha.add(("microw8", hashlib.sha256(uw8.read_bytes()).hexdigest()))
        for zzt in (STARTERS_DIR / "zzt").glob("*.zzt"):
            authentic_sys_sha.add(("zzt", hashlib.sha256(zzt.read_bytes()).hexdigest()))

        # Must have ZERO collisions with manual fixtures & vendored descriptors
        existing_ids, existing_sys_sha, existing_sys_cart = gen._parse_existing_descriptors(
            [gen.FIXTURES_PATH, gen.VENDORED_MANUAL_PATH]
        )
        seen_ids = set(existing_ids)
        seen_sys_sha = set(existing_sys_sha)
        seen_sys_cart = set(existing_sys_cart)

        for d in descriptors:
            did = d["descriptorId"]
            sid = d["systemId"]
            cid = d["cartridgeId"]
            sha = d["cartridgeSha256"]
            self.assertEqual(d["schema"], "id.vm-watch/v1")
            self.assertRegex(sha, r"^[0-9a-f]{64}$")
            self.assertIn(
                (sid, sha),
                authentic_sys_sha,
                f"Descriptor {did} SHA-256 {sha} is not backed by an authentic ROM/lockfile entry",
            )
            self.assertNotIn(did, seen_ids, f"Duplicate descriptorId {did}")
            self.assertNotIn((sid, sha), seen_sys_sha, f"Duplicate (systemId, sha256) {(sid, sha)}")
            self.assertNotIn((sid, cid), seen_sys_cart, f"Duplicate (systemId, cartridgeId) {(sid, cid)}")
            seen_ids.add(did)
            seen_sys_sha.add((sid, sha))
            seen_sys_cart.add((sid, cid))

        # Verify static local analyzers produced real hits (CHIP-8 FX33 ROMs may be
        # upgraded to traced descriptors in descriptors-vendored.mjs, so check both
        # direct analyzer hits and full coverage across manual + generated descriptors).
        fx33_roms = []
        for rom in sorted(CHIP8_ROMS_DIR.glob("*.ch8")):
            rom_bytes = rom.read_bytes()
            if gen._analyze_chip8_rom(rom_bytes, "chip8")["kind"] == "fx33_bcd":
                fx33_roms.append((rom.name, hashlib.sha256(rom_bytes).hexdigest()))
        self.assertGreaterEqual(len(fx33_roms), 8)
        for rom_name, sha in fx33_roms:
            self.assertTrue(
                any((sid, sha) in seen_sys_sha for sid in ("chip8", "superchip", "xochip")),
                f"FX33 ROM {rom_name} ({sha}) is not covered by manual or generated descriptors",
            )
        self.assertEqual(summary["byOrigin"].get("local_starter_microw8", 0), 8)
        self.assertEqual(summary["byOrigin"].get("local_starter_zzt", 0), 10)

        # Verify generated ESM is portable for workerd (zero node:*, zero eval, zero new Function)
        esm = OUT_PATH.read_text(encoding="utf-8")
        self.assertIsNone(re.search(r"""(?:from\s+["']node:|import\s*\(\s*["']node:|require\s*\(\s*["']node:)""", esm))
        self.assertIsNone(re.search(r"\beval\s*\(", esm))
        self.assertIsNone(re.search(r"\bnew\s+Function\s*\(", esm))

    def test_all_25_vms_have_nonzero_vendored_coverage(self) -> None:
        gen = _load_generator()
        descriptors, _summary = gen.build_descriptors(REPO_ROOT)
        _existing_ids, existing_sys_sha, existing_sys_cart = gen._parse_existing_descriptors(
            [gen.FIXTURES_PATH, gen.VENDORED_MANUAL_PATH]
        )

        covered_sys_sha = set(existing_sys_sha)
        covered_sys_cart = set(existing_sys_cart)
        for d in descriptors:
            covered_sys_sha.add((d["systemId"], d["cartridgeSha256"].lower()))
            covered_sys_cart.add((d["systemId"], d["cartridgeId"]))

        vc = json.loads(VENDORED_JSON_PATH.read_text(encoding="utf-8"))
        carts = vc if isinstance(vc, list) else vc.get("cartridges", [])

        by_sys_total: dict[str, int] = {}
        by_sys_covered: dict[str, int] = {}
        for c in carts:
            sid = str(c["systemId"])
            sha = str(c["sha256"]).lower()
            cid = str(c["cartridgeId"])
            by_sys_total[sid] = by_sys_total.get(sid, 0) + 1
            if (sid, sha) in covered_sys_sha or (sid, cid) in covered_sys_cart:
                by_sys_covered[sid] = by_sys_covered.get(sid, 0) + 1

        self.assertEqual(len(by_sys_total), 25, f"Expected 25 VMs in vendored-cartridges.json, got {len(by_sys_total)}")
        zero_vms = [sid for sid in sorted(by_sys_total) if by_sys_covered.get(sid, 0) == 0]
        self.assertEqual(zero_vms, [], f"VMs with 0% vendored RAM-watch coverage: {zero_vms}")
        self.assertGreaterEqual(sum(by_sys_covered.values()), 1150)


if __name__ == "__main__":
    unittest.main()
