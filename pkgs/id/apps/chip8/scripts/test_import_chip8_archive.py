#!/usr/bin/env python3
"""Unit, negative, CLI-contract (#3352), and property tests for import_chip8_archive.py (#31678)."""

from __future__ import annotations

import copy
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import unittest

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

import import_chip8_archive as imp  # noqa: E402

SCRIPT_PATH = SCRIPT_DIR / "import_chip8_archive.py"


def run_cli(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT_PATH), *args],
        capture_output=True,
        text=True,
        check=False,
    )


class TestChip8ArchiveImporter(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.inventory = imp.read_regular_json(imp.DEFAULT_INVENTORY)
        cls.manifest = imp.read_regular_json(imp.DEFAULT_MANIFEST)
        cls.notice_json = imp.read_regular_json(imp.DEFAULT_NOTICE_JSON)
        cls.notices_md = imp.read_regular_bytes(imp.DEFAULT_NOTICES_MD).decode("utf-8")
        cls.sample_entry = copy.deepcopy(cls.manifest["cartridges"][0])
        cls.sample_rom = imp.read_regular_bytes(
            imp.DEFAULT_ROMS_DIR / f"{cls.sample_entry['id']}.ch8"
        )

    def test_cli_strictness_3352(self) -> None:
        """Oracle (#3352): unknown, abbreviated, missing, conflicting, and misplaced args exit 2."""
        bad_cases = [
            ("--unknown-flag",),
            ("--ver",),
            ("--verify", "--generate"),
            ("--validate-rom",),
            ("--validate-rom", "--candidate-json", "a.json"),
            ("--verify", "--candidate-json", "a.json", "--rom-file", "b.ch8"),
            ("--verify", "--cc0-legalcode", "cc0.txt"),
            ("--verify", "--inventory", ""),
            (),
        ]
        for args in bad_cases:
            with self.subTest(args=args):
                proc = run_cli(*args)
                self.assertEqual(proc.returncode, 2, msg=f"args={args} stderr={proc.stderr}")

    def test_cli_rejects_symlink_inputs(self) -> None:
        """Oracle (#3352): symlink inputs are rejected with exit code 2."""
        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            cand = td / "cand.json"
            cand.write_text(json.dumps(self.sample_entry), encoding="utf-8")
            rom_target = td / "real.ch8"
            rom_target.write_bytes(self.sample_rom)
            rom_link = td / "link.ch8"
            os.symlink(rom_target, rom_link)
            proc = run_cli("--validate-rom", "--candidate-json", str(cand), "--rom-file", str(rom_link))
            self.assertEqual(proc.returncode, 2)
            self.assertIn("non-symlink", proc.stderr)

    def test_inventory_integrity_and_exact_counts(self) -> None:
        """Oracle (M0 audit): inventory has 104 entries with exact 40/17/19/12/0/16 verdict counts."""
        self.assertEqual(imp.validate_inventory(self.inventory), [])
        self.assertEqual(self.inventory["totalEntries"], 104)
        self.assertEqual(
            self.inventory["counts"],
            {
                "ALLOW_BASE_CHIP8": 40,
                "ALLOW_AFTER_31680_SCHIP": 17,
                "ALLOW_AFTER_31680_XOCHIP": 19,
                "HOLD_MISSING_LICENSE": 12,
                "EXCLUDE_NC_OR_GPL": 0,
                "EXCLUDE_TRADEMARK_CLONE": 16,
            },
        )
        self.assertEqual(self.inventory["upstreamRevision"], imp.PINNED_REVISION)
        self.assertTrue(self.inventory["policy"]["noNC"])
        self.assertTrue(self.inventory["policy"]["noGPL"])

    def test_all_40_roms_match_sha256_blob_sha1_and_size(self) -> None:
        """Oracle (live chip8Archive tree + SHA-256): all 40 local .ch8 ROMs verify byte-for-byte."""
        self.assertEqual(self.manifest["totalCartridges"], 40)
        inv_by_id = {e["id"]: e for e in self.inventory["entries"]}
        total = 0
        for entry in self.manifest["cartridges"]:
            rom_path = imp.DEFAULT_ROMS_DIR / f"{entry['id']}.ch8"
            data = imp.read_regular_bytes(rom_path)
            total += len(data)
            self.assertEqual(imp.validate_manifest_entry(entry, data, inv_by_id), [])
            self.assertEqual(imp.sha256_hex(data), entry["sha256"])
            self.assertEqual(imp.git_blob_sha1(data), entry["gitBlobSha1"])
            self.assertEqual(len(data), entry["sizeBytes"])
            self.assertLessEqual(len(data), imp.MAX_BASE_CHIP8_ROM_BYTES)
        self.assertEqual(self.manifest["totalBytes"], total)

    def test_verify_cli_passes_offline(self) -> None:
        """Oracle (#31678): --verify succeeds offline with exit 0 and JSON summary."""
        proc = run_cli("--verify", "--json")
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        payload = json.loads(proc.stdout)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["inventoryTotal"], 104)
        self.assertEqual(payload["approvedCartridges"], 40)

    def test_negative_license_and_policy_gates(self) -> None:
        """Oracle (licensing policy): missing, NC, GPL, LGPL, AGPL licenses are rejected fail-closed."""
        for bad_spdx in ("", "   ", None, "CC-BY-NC-4.0", "CC-BY-NC-SA-4.0", "GPL-3.0-only", "LGPL-2.1", "AGPL-3.0-only", "MIT"):
            with self.subTest(spdx=bad_spdx):
                cand = copy.deepcopy(self.sample_entry)
                cand["spdx"] = bad_spdx
                errs = imp.validate_manifest_entry(cand, self.sample_rom)
                self.assertTrue(errs, f"expected failure for spdx={bad_spdx!r}")

        cand = copy.deepcopy(self.sample_entry)
        cand["licenseEvidence"] = ""
        self.assertTrue(imp.validate_manifest_entry(cand, self.sample_rom))

    def test_negative_digest_size_profile_verdict_path_revision(self) -> None:
        """Oracle (#31678): digest, blob SHA-1, size, profile, verdict, path traversal, and revision mismatches fail."""
        cases: list[tuple[str, dict, bytes]] = []

        bad_sha = copy.deepcopy(self.sample_entry)
        bad_sha["sha256"] = "0" * 64
        cases.append(("sha256_mismatch", bad_sha, self.sample_rom))

        bad_blob = copy.deepcopy(self.sample_entry)
        bad_blob["gitBlobSha1"] = "f" * 40
        cases.append(("blob_sha1_mismatch", bad_blob, self.sample_rom))

        oversized_rom = b"\x00" * (imp.MAX_BASE_CHIP8_ROM_BYTES + 1)
        oversized = copy.deepcopy(self.sample_entry)
        oversized["sizeBytes"] = len(oversized_rom)
        oversized["sha256"] = imp.sha256_hex(oversized_rom)
        oversized["gitBlobSha1"] = imp.git_blob_sha1(oversized_rom)
        oversized["deepLink"] = f"/try/system/chip8/cart/{oversized['id']}/?sha256={oversized['sha256'][:12]}"
        cases.append(("oversized_rom", oversized, oversized_rom))

        empty = copy.deepcopy(self.sample_entry)
        empty["sizeBytes"] = 0
        empty["sha256"] = imp.sha256_hex(b"")
        empty["gitBlobSha1"] = imp.git_blob_sha1(b"")
        empty["deepLink"] = f"/try/system/chip8/cart/{empty['id']}/?sha256={empty['sha256'][:12]}"
        cases.append(("empty_rom", empty, b""))

        for prof in ("schip", "xochip"):
            bad_prof = copy.deepcopy(self.sample_entry)
            bad_prof["profileId"] = prof
            cases.append((f"profile_{prof}", bad_prof, self.sample_rom))

        for verdict in ("HOLD_MISSING_LICENSE", "EXCLUDE_TRADEMARK_CLONE", "EXCLUDE_NC_OR_GPL", "ALLOW_AFTER_31680_SCHIP"):
            bad_v = copy.deepcopy(self.sample_entry)
            bad_v["verdict"] = verdict
            cases.append((f"verdict_{verdict}", bad_v, self.sample_rom))

        for bad_id in ("../escape", "a/b", "a\\b", ".hidden"):
            bad_path = copy.deepcopy(self.sample_entry)
            bad_path["id"] = bad_id
            bad_path["cartridgeId"] = f"chip8/{bad_id}"
            cases.append((f"traversal_id_{bad_id}", bad_path, self.sample_rom))

        bad_rom_path = copy.deepcopy(self.sample_entry)
        bad_rom_path["romPath"] = "pkgs/id/apps/chip8/cartridges/roms/../escape.ch8"
        cases.append(("traversal_rom_path", bad_rom_path, self.sample_rom))

        bad_rev = copy.deepcopy(self.sample_entry)
        bad_rev["upstreamRevision"] = "deadbeef" * 5
        cases.append(("unpinned_revision", bad_rev, self.sample_rom))

        for name, entry, data in cases:
            with self.subTest(case=name):
                errs = imp.validate_manifest_entry(entry, data)
                self.assertTrue(errs, f"expected validation error for {name}")

        # Exercise one negative case through --validate-rom CLI to verify exit code 1.
        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            cand = td / "bad.json"
            cand.write_text(json.dumps(bad_sha), encoding="utf-8")
            rom = td / "rom.ch8"
            rom.write_bytes(self.sample_rom)
            proc = run_cli("--validate-rom", "--candidate-json", str(cand), "--rom-file", str(rom), "--json")
            self.assertEqual(proc.returncode, 1)
            self.assertFalse(json.loads(proc.stderr)["ok"])

    def test_verify_rejects_duplicate_manifest_id(self) -> None:
        """Oracle (#31678): duplicate cartridge IDs in manifest.json fail --verify with exit 1."""
        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            dup = copy.deepcopy(self.manifest)
            dup["cartridges"].append(copy.deepcopy(dup["cartridges"][0]))
            dup["totalCartridges"] = len(dup["cartridges"])
            mpath = td / "manifest.json"
            mpath.write_text(json.dumps(dup), encoding="utf-8")
            proc = run_cli("--verify", "--manifest", str(mpath))
            self.assertEqual(proc.returncode, 1)
            self.assertIn("duplicate manifest id", proc.stderr)

    def test_property_random_byte_flip_fails_verification(self) -> None:
        """Oracle (cryptographic integrity PBT): flipping any byte deterministically fails SHA-256 & blob SHA-1."""
        rng = random.Random(0x31678)
        for _ in range(48):
            idx = rng.randrange(len(self.sample_rom))
            mask = rng.randint(1, 255)
            tampered = bytearray(self.sample_rom)
            tampered[idx] ^= mask
            errs = imp.validate_manifest_entry(self.sample_entry, bytes(tampered))
            self.assertTrue(any("sha256 digest mismatch" in e for e in errs))
            self.assertTrue(any("gitBlobSha1 mismatch" in e for e in errs))

    def test_property_random_forbidden_spdx_rejected(self) -> None:
        """Oracle (licensing PBT): any synthesized SPDX carrying NC/GPL/AGPL/LGPL tokens is rejected."""
        rng = random.Random(0x50167)
        prefixes = ["CC-BY", "CUSTOM", "LIB", "APP", "TEST"]
        forbidden = ["NC", "NonCommercial", "GPL", "AGPL", "LGPL"]
        suffixes = ["1.0", "2.0", "3.0-only", "4.0", "only"]
        for _ in range(40):
            spdx = f"{rng.choice(prefixes)}-{rng.choice(forbidden)}-{rng.choice(suffixes)}"
            errs = imp.validate_license_field(spdx, "some evidence")
            self.assertTrue(any("forbidden NC/GPL" in e for e in errs), f"spdx={spdx}")

    def test_notice_parity_and_offline_generate_determinism(self) -> None:
        """Oracle (#31678): chip8-archive.json and THIRD_PARTY_NOTICES.md cover every shipped ROM 1:1."""
        self.assertEqual(self.notice_json["spdx"], "CC0-1.0")
        self.assertTrue(self.notice_json["noNC"])
        self.assertTrue(self.notice_json["noGPL"])
        self.assertEqual(len(self.notice_json["cartridges"]), 40)
        for c in self.manifest["cartridges"]:
            self.assertIn(c["cartridgeId"], self.notices_md)
            self.assertIn(c["sha256"], self.notices_md)

        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            mpath = td / "manifest.json"
            njson = td / "chip8-archive.json"
            nmd = td / "THIRD_PARTY_NOTICES.md"
            proc = run_cli(
                "--generate",
                "--manifest",
                str(mpath),
                "--notice-json",
                str(njson),
                "--notices-md",
                str(nmd),
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertEqual(mpath.read_text(encoding="utf-8"), imp.DEFAULT_MANIFEST.read_text(encoding="utf-8"))
            self.assertEqual(njson.read_text(encoding="utf-8"), imp.DEFAULT_NOTICE_JSON.read_text(encoding="utf-8"))
            self.assertEqual(nmd.read_text(encoding="utf-8"), imp.DEFAULT_NOTICES_MD.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
