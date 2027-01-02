#!/usr/bin/env python3
"""Unit, negative, CLI-contract (#3352), and property tests for import_chip8_archive.py (#31678)."""

from __future__ import annotations

import copy
import io
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import jsonschema

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

import import_chip8_archive as imp  # noqa: E402
import host_overlay as overlay  # noqa: E402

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
        cls.sample_id = imp.extract_upstream_id(cls.sample_entry["upstreamUrl"])
        assert cls.sample_id is not None
        cls.sample_rom = imp.read_regular_bytes(
            imp.DEFAULT_ROMS_DIR / f"{cls.sample_id}.ch8"
        )

    def test_cli_strictness_3352(self) -> None:
        """Oracle (#3352): unknown, abbreviated, missing, conflicting, mode-irrelevant, and stray positional args exit 2."""
        bad_cases = [
            ("--unknown-flag",),
            ("--ver",),
            ("--verify", "--generate"),
            ("--verify", "stray-positional"),
            ("--validate-rom",),
            ("--validate-rom", "--candidate-json", "a.json"),
            ("--validate-rom", "--candidate-json", "a.json", "--rom-file", "b.ch8", "--roms-dir", "roms"),
            ("--validate-rom", "--candidate-json", "a.json", "--rom-file", "b.ch8", "--manifest", "m.json"),
            ("--fetch-base", "--manifest", "m.json"),
            ("--fetch-base", "--notice-json", "n.json"),
            ("--fetch-base", "--notices-md", "N.md"),
            ("--fetch-base", "--cc0-legalcode", "cc0.txt"),
            ("--verify", "--candidate-json", "a.json", "--rom-file", "b.ch8"),
            ("--verify", "--cc0-legalcode", "cc0.txt"),
            ("--verify", "--inventory", ""),
            (),
        ]
        for args in bad_cases:
            with self.subTest(args=args):
                proc = run_cli(*args)
                self.assertEqual(proc.returncode, 2, msg=f"args={args} stderr={proc.stderr}")

    def test_cli_rejects_symlink_inputs_and_roms_dir(self) -> None:
        """Oracle (#3352): symlink inputs, dangling symlink outputs, symlinked parent dirs, and symlinked --roms-dir exit 2 / raise OSError."""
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

            # Dangling symlink rejected by write_regular_bytes.
            dangling = td / "dangling.json"
            os.symlink(td / "does-not-exist.json", dangling)
            with self.assertRaises(OSError):
                imp.write_regular_bytes(dangling, b"{}")

            # Symlinked parent directory rejected by write_regular_bytes.
            real_dir = td / "real_dir"
            real_dir.mkdir()
            dir_link = td / "dir_link"
            os.symlink(real_dir, dir_link)
            with self.assertRaises(OSError):
                imp.write_regular_bytes(dir_link / "out.json", b"{}")

            # Symlinked --roms-dir rejected by --fetch-base, --generate, and --verify.
            roms_link = td / "roms_link"
            os.symlink(imp.DEFAULT_ROMS_DIR, roms_link)
            proc_fetch = run_cli("--fetch-base", "--roms-dir", str(roms_link))
            self.assertEqual(proc_fetch.returncode, 2)
            self.assertIn("symlink", proc_fetch.stderr)

            proc_gen = run_cli(
                "--generate",
                "--roms-dir",
                str(roms_link),
                "--manifest",
                str(td / "m.json"),
                "--notice-json",
                str(td / "n.json"),
                "--notices-md",
                str(td / "N.md"),
            )
            self.assertEqual(proc_gen.returncode, 2)
            self.assertIn("symlink", proc_gen.stderr)

            proc_ver = run_cli("--verify", "--roms-dir", str(roms_link))
            self.assertEqual(proc_ver.returncode, 1)
            self.assertIn("symlink", proc_ver.stderr)

    def test_fetch_url_prefix_and_bounded_read(self) -> None:
        """Oracle (#31678): fetch_url enforces pinned URL prefix and bounded read before buffering."""
        with self.assertRaises(ValueError):
            imp.fetch_url("https://example.com/evil.ch8")

        class FakeResp(io.BytesIO):
            status = 200

            def __enter__(self) -> "FakeResp":
                return self

            def __exit__(self, *args: object) -> None:
                self.close()

        oversized = b"\x01" * (imp.MAX_BASE_CHIP8_ROM_BYTES + 10)
        url = f"{imp.EXPECTED_RAW_PREFIX}1dcell.ch8"
        with mock.patch("urllib.request.urlopen", return_value=FakeResp(oversized)):
            with self.assertRaises(OSError) as ctx:
                imp.fetch_url(url, max_bytes=imp.MAX_BASE_CHIP8_ROM_BYTES)
            self.assertIn("exceeded", str(ctx.exception))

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

    def test_all_76_roms_match_m1_schema_sha256_blob_sha1_and_size(self) -> None:
        """Oracle (M1 cartridge-manifest/v1 + live chip8Archive tree): all 76 ROMs (40 chip8 + 17 superchip + 19 xochip) verify byte-for-byte."""
        self.assertEqual(self.manifest["totalCartridges"], 76)
        inv_by_id = {e["id"]: e for e in self.inventory["entries"]}
        expected_keys = imp.M1_MANIFEST_REQUIRED_KEYS | {"vendorUrl", "vendorRevision", "licenseState", "boardId"}
        by_profile = {"chip8": 0, "superchip": 0, "xochip": 0}
        total = 0
        for entry in self.manifest["cartridges"]:
            self.assertEqual(set(entry.keys()), expected_keys)
            self.assertEqual(entry["vendorRevision"], imp.VENDOR_REVISION)
            self.assertEqual(entry["licenseState"], "declared")
            self.assertIn(f"/blob/{imp.VENDOR_REVISION}/roms/", entry["vendorUrl"])
            slug = entry["cartridgeId"].split("/", 1)[1]
            self.assertEqual(entry["boardId"], f"system:{entry['profileId']}:cart:{slug}")
            by_profile[entry["profileId"]] += 1
            eid = imp.extract_upstream_id(entry["upstreamUrl"])
            assert eid is not None
            rom_path = imp.DEFAULT_ROMS_DIR / f"{eid}.ch8"
            data = imp.read_regular_bytes(rom_path)
            total += len(data)
            self.assertEqual(imp.validate_manifest_entry(entry, data, inv_by_id), [])
            self.assertEqual(imp.sha256_hex(data), entry["sha256"])
            self.assertEqual(imp.git_blob_sha1(data), inv_by_id[eid]["gitBlobSha1"])
            self.assertEqual(len(data), entry["sizeBytes"])
            self.assertLessEqual(len(data), imp.MAX_ROM_BYTES_BY_PROFILE[entry["profileId"]])
        self.assertEqual(by_profile, {"chip8": 40, "superchip": 17, "xochip": 19})
        self.assertEqual(self.manifest["totalBytes"], total)

    def test_console_rows_match_approved_metadata(self) -> None:
        """Oracle: exact approved profile, instructions per frame, controls and credit."""
        source = {e["id"]: e for e in self.inventory["entries"]}
        notices = {n["cartridgeId"]: n for n in self.notice_json["cartridges"]}
        for cart in self.manifest["cartridges"]:
            item = notices[cart["cartridgeId"]]
            entry = source[imp.extract_upstream_id(cart["upstreamUrl"])]
            self.assertEqual(item["tickrate"], entry["tickrate"])
            for field in ("description", "keyMap", "quirks", "systemId", "profileId"):
                self.assertEqual(item[field], cart[field])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "wrong.json"
            for field, value in (("tickrate", True), ("profileId", "xochip"), ("description", "")):
                changed = copy.deepcopy(self.notice_json)
                changed["cartridges"][0][field] = value
                path.write_text(json.dumps(changed), encoding="utf-8")
                self.assertEqual(run_cli("--verify", "--notice-json", str(path)).returncode, 1)

    def test_verify_cli_passes_offline(self) -> None:
        """Oracle (#31678): --verify succeeds offline with exit 0 and JSON summary."""
        proc = run_cli("--verify", "--json")
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        payload = json.loads(proc.stdout)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["inventoryTotal"], 104)
        self.assertEqual(payload["approvedCartridges"], 76)

    def test_negative_license_and_policy_gates(self) -> None:
        """Oracle (licensing policy): missing, NC, GPL, GPLv3, LGPLv2, AGPLv3, GPL3 licenses fail closed."""
        bad_tokens = (
            "",
            "   ",
            None,
            "CC-BY-NC-4.0",
            "CC-BY-NC-SA-4.0",
            "GPL-3.0-only",
            "GPLv3",
            "GPLv3-or-later",
            "GPL3",
            "LGPL-2.1",
            "LGPLv2",
            "LGPLv2.1",
            "AGPL-3.0-only",
            "AGPLv3",
            "MIT",
        )
        for bad_spdx in bad_tokens:
            with self.subTest(spdx=bad_spdx):
                cand = copy.deepcopy(self.sample_entry)
                cand["spdx"] = bad_spdx
                errs = imp.validate_manifest_entry(cand, self.sample_rom)
                self.assertTrue(errs, f"expected failure for spdx={bad_spdx!r}")
                if isinstance(bad_spdx, str) and ("GPL" in bad_spdx or "NC" in bad_spdx):
                    self.assertTrue(
                        any("forbidden NC/GPL" in e for e in errs),
                        f"expected forbidden NC/GPL error for {bad_spdx!r}, got {errs}",
                    )

        cand = copy.deepcopy(self.sample_entry)
        cand["licenseEvidence"] = ""
        self.assertTrue(imp.validate_manifest_entry(cand, self.sample_rom))

    def test_negative_digest_size_profile_verdict_date_extra_keys_and_revision(self) -> None:
        """Oracle (M1 + #31678): digest, size, profile, verdict, releaseDate, extra keys, path, and revision mismatches fail."""
        cases: list[tuple[str, dict, bytes]] = []

        bad_sha = copy.deepcopy(self.sample_entry)
        bad_sha["sha256"] = "0" * 64
        cases.append(("sha256_mismatch", bad_sha, self.sample_rom))

        oversized_rom = b"\x00" * (imp.MAX_BASE_CHIP8_ROM_BYTES + 1)
        oversized = copy.deepcopy(self.sample_entry)
        oversized["sizeBytes"] = len(oversized_rom)
        oversized["sha256"] = imp.sha256_hex(oversized_rom)
        oversized["deepLink"] = f"/try/system/chip8/cart/{imp.to_kebab_slug(self.sample_id)}/?sha256={oversized['sha256'][:12]}"
        cases.append(("oversized_rom", oversized, oversized_rom))

        empty = copy.deepcopy(self.sample_entry)
        empty["sizeBytes"] = 0
        empty["sha256"] = imp.sha256_hex(b"")
        empty["deepLink"] = f"/try/system/chip8/cart/{imp.to_kebab_slug(self.sample_id)}/?sha256={empty['sha256'][:12]}"
        cases.append(("empty_rom", empty, b""))

        for prof in ("schip", "megachip"):
            bad_prof = copy.deepcopy(self.sample_entry)
            bad_prof["profileId"] = prof
            cases.append((f"profile_{prof}", bad_prof, self.sample_rom))

        for verdict in (
            "HOLD_MISSING_LICENSE",
            "EXCLUDE_TRADEMARK_CLONE",
            "EXCLUDE_NC_OR_GPL",
            "BOGUS_UNAPPROVED",
        ):
            bad_v = copy.deepcopy(self.sample_entry)
            bad_v["verdict"] = verdict
            cases.append((f"verdict_{verdict}", bad_v, self.sample_rom))

        bad_vendor = copy.deepcopy(self.sample_entry)
        bad_vendor["vendorUrl"] = "https://github.com/developing-today-vendored/chip8Archive/tree/main"
        cases.append(("vendor_branch_ref", bad_vendor, self.sample_rom))

        bad_state = copy.deepcopy(self.sample_entry)
        bad_state["licenseState"] = "bogus"
        cases.append(("bad_license_state", bad_state, self.sample_rom))

        extra_key = copy.deepcopy(self.sample_entry)
        extra_key["unexpectedExtra"] = 123
        cases.append(("extra_key", extra_key, self.sample_rom))

        for bad_date in ("", "2020/01/01", "2020-13-01", "2020-02-30", "20-01-01", None):
            bad_d = copy.deepcopy(self.sample_entry)
            bad_d["releaseDate"] = bad_date
            cases.append((f"releaseDate_{bad_date!r}", bad_d, self.sample_rom))

        for bad_url in (
            f"{imp.EXPECTED_RAW_PREFIX}../escape.ch8",
            "https://example.com/roms/1dcell.ch8",
            f"https://raw.githubusercontent.com/JohnEarnest/chip8Archive/{'0' * 40}/roms/1dcell.ch8",
        ):
            bad_u = copy.deepcopy(self.sample_entry)
            bad_u["upstreamUrl"] = bad_url
            cases.append((f"bad_url_{bad_url}", bad_u, self.sample_rom))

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

    def test_verify_rejects_non_dict_policy_and_tampered_headers(self) -> None:
        """Oracle (fail-closed): non-dict policy and tampered top-level manifest/notice headers exit 1 with no traceback."""
        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            # Non-dict policy in manifest.json.
            bad_policy = copy.deepcopy(self.manifest)
            bad_policy["policy"] = "not-a-dict"
            mpath = td / "manifest.json"
            mpath.write_text(json.dumps(bad_policy), encoding="utf-8")
            proc = run_cli("--verify", "--manifest", str(mpath))
            self.assertEqual(proc.returncode, 1)
            self.assertNotIn("Traceback", proc.stderr)
            self.assertIn("policy", proc.stderr)

            # Tampered manifest top-level fields.
            for field, val in (
                ("schema", "wrong"),
                ("systemId", "wasm4"),
                ("profileId", "schip"),
                ("spdx", "MIT"),
                ("sourceRepo", "https://example.com/repo"),
                ("upstreamRevision", "0" * 40),
            ):
                with self.subTest(manifest_field=field):
                    tampered = copy.deepcopy(self.manifest)
                    tampered[field] = val
                    mpath.write_text(json.dumps(tampered), encoding="utf-8")
                    proc = run_cli("--verify", "--manifest", str(mpath))
                    self.assertEqual(proc.returncode, 1)
                    self.assertNotIn("Traceback", proc.stderr)

            # Tampered notice JSON header fields and duplicate notice entry.
            npath = td / "chip8-archive.json"
            for field, val in (
                ("schema", "id.platform-notice/v1"),
                ("systemId", "wasm4"),
                ("component", "wrong"),
                ("spdx", "MIT"),
                ("upstreamUrl", "https://example.com"),
                ("revision", "0" * 40),
                ("commercialUse", False),
                ("copyleftFamily", "weak-mpl2"),
                ("licenseText", "short"),
                ("noNC", False),
                ("noGPL", False),
                ("totalCartridges", 75),
            ):
                with self.subTest(notice_field=field):
                    tampered = copy.deepcopy(self.notice_json)
                    tampered[field] = val
                    npath.write_text(json.dumps(tampered), encoding="utf-8")
                    proc = run_cli("--verify", "--notice-json", str(npath))
                    self.assertEqual(proc.returncode, 1)
                    self.assertNotIn("Traceback", proc.stderr)

            dup_notice = copy.deepcopy(self.notice_json)
            dup_notice["cartridges"].append(copy.deepcopy(dup_notice["cartridges"][0]))
            dup_notice["totalCartridges"] = len(dup_notice["cartridges"])
            npath.write_text(json.dumps(dup_notice), encoding="utf-8")
            proc = run_cli("--verify", "--notice-json", str(npath))
            self.assertEqual(proc.returncode, 1)
            self.assertIn("duplicate cartridgeId", proc.stderr)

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

    def test_verify_rejects_swapped_notice_row_hashes(self) -> None:
        """Oracle (Challenger #1): swapping SHA-256 digests between two THIRD_PARTY_NOTICES.md rows fails --verify."""
        c0 = self.manifest["cartridges"][0]
        c1 = self.manifest["cartridges"][1]
        h0, h1 = c0["sha256"], c1["sha256"]
        self.assertNotEqual(h0, h1)
        swapped = self.notices_md.replace(h0, "__SWAP__").replace(h1, h0).replace("__SWAP__", h1)
        with tempfile.TemporaryDirectory() as tmp:
            nmd = Path(tmp) / "THIRD_PARTY_NOTICES.md"
            nmd.write_text(swapped, encoding="utf-8")
            proc = run_cli("--verify", "--notices-md", str(nmd))
            self.assertEqual(proc.returncode, 1)
            self.assertIn("sha256 mismatch on row", proc.stderr)

    def test_verify_rejects_uppercase_orphan_ch8_and_stray_file(self) -> None:
        """Oracle (Challenger #2): uppercase rogue.CH8 and non-.ch8 stray files in roms/ fail --verify."""
        with tempfile.TemporaryDirectory() as tmp:
            roms_copy = Path(tmp) / "roms"
            roms_copy.mkdir()
            for child in imp.DEFAULT_ROMS_DIR.iterdir():
                (roms_copy / child.name).write_bytes(child.read_bytes())
            (roms_copy / "rogue.CH8").write_bytes(b"\x00\xe0")
            (roms_copy / "stray.txt").write_text("nope", encoding="utf-8")
            proc = run_cli("--verify", "--roms-dir", str(roms_copy))
            self.assertEqual(proc.returncode, 1)
            self.assertIn("rogue.CH8", proc.stderr)
            self.assertIn("stray.txt", proc.stderr)

    def test_property_random_byte_flip_fails_verification(self) -> None:
        """Oracle (cryptographic integrity PBT): flipping any byte deterministically fails SHA-256 verification."""
        rng = random.Random(0x31678)
        inv_by_id = {e["id"]: e for e in self.inventory["entries"]}
        for _ in range(48):
            idx = rng.randrange(len(self.sample_rom))
            mask = rng.randint(1, 255)
            tampered = bytearray(self.sample_rom)
            tampered[idx] ^= mask
            errs = imp.validate_manifest_entry(self.sample_entry, bytes(tampered), inv_by_id)
            self.assertTrue(any("sha256 digest mismatch" in e for e in errs))
            self.assertTrue(any("gitBlobSha1 mismatch" in e for e in errs))

    def test_property_random_forbidden_spdx_rejected(self) -> None:
        """Oracle (licensing PBT): any synthesized SPDX carrying NC/GPL/AGPL/LGPL tokens is rejected."""
        rng = random.Random(0x50167)
        prefixes = ["CC-BY", "CUSTOM", "LIB", "APP", "TEST"]
        forbidden = ["NC", "NonCommercial", "GPL", "GPLv3", "AGPL", "AGPLv3", "LGPL", "LGPLv2"]
        suffixes = ["1.0", "2.0", "3.0-only", "4.0", "only"]
        for _ in range(40):
            spdx = f"{rng.choice(prefixes)}-{rng.choice(forbidden)}-{rng.choice(suffixes)}"
            errs = imp.validate_license_field(spdx, "some evidence")
            self.assertTrue(any("forbidden NC/GPL" in e for e in errs), f"spdx={spdx}")

    def test_verify_requires_the_archive_grant_for_the_exact_revision(self) -> None:
        self.assertEqual(
            self.notice_json["licenseUrl"],
            f"{imp.PINNED_REPO}/blob/{imp.PINNED_REVISION}/Readme.md",
        )
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "notice.json"
            for url in (None, f"{imp.PINNED_REPO}/blob/main/Readme.md"):
                with self.subTest(url=url):
                    notice = self.notice_json.copy()
                    if url is None:
                        del notice["licenseUrl"]
                    else:
                        notice["licenseUrl"] = url
                    path.write_text(json.dumps(notice), encoding="utf-8")
                    proc = run_cli("--verify", "--notice-json", str(path))
                    self.assertEqual(proc.returncode, 1, msg=proc.stderr)
                    self.assertIn("licenseUrl", proc.stderr + proc.stdout)

    def test_notice_parity_and_offline_generate_determinism(self) -> None:
        """Oracle (#31678 + M1): chip8-archive.json and THIRD_PARTY_NOTICES.md cover every shipped ROM 1:1."""
        self.assertEqual(self.notice_json["schema"], "id.license-notice/v1")
        self.assertEqual(self.notice_json["systemId"], "chip8")
        self.assertEqual(self.notice_json["spdx"], "CC0-1.0")
        self.assertTrue(self.notice_json["commercialUse"])
        self.assertEqual(self.notice_json["copyleftFamily"], "none")
        self.assertTrue(self.notice_json["noNC"])
        self.assertTrue(self.notice_json["noGPL"])
        self.assertEqual(self.notice_json["vendorRevision"], imp.VENDOR_REVISION)
        self.assertEqual(self.notice_json["licenseState"], "declared")
        self.assertEqual(len(self.notice_json["cartridges"]), 76)
        rows, row_errs = imp.parse_notices_table_rows(self.notices_md)
        self.assertEqual(row_errs, [])
        for c in self.manifest["cartridges"]:
            self.assertEqual(rows.get(c["cartridgeId"]), c["sha256"])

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

    def test_tier5_rejects_non_shippable_license_state_and_bad_vendor_url(self) -> None:
        """Oracle (Tier 5 #4): disagreement/unknown licenseState, unpaired vendorUrl, userinfo, and unanchored vendorUrl fail closed."""
        for bad_state in ("disagreement", "unknown", "invalid"):
            bad = copy.deepcopy(self.sample_entry)
            bad["licenseState"] = bad_state
            errs = imp.validate_manifest_entry(bad, self.sample_rom)
            self.assertTrue(any("licenseState" in e for e in errs), msg=f"state={bad_state} errs={errs}")

        unpaired = copy.deepcopy(self.sample_entry)
        unpaired.pop("vendorRevision", None)
        errs_unpaired = imp.validate_manifest_entry(unpaired, self.sample_rom)
        self.assertTrue(any("vendorRevision" in e for e in errs_unpaired), msg=errs_unpaired)

        bad_vurl = copy.deepcopy(self.sample_entry)
        bad_vurl["vendorUrl"] = f"https://github.com/developing-today-vendored/chip8Archive/tree/develop/blob/{imp.VENDOR_REVISION}"
        errs_branch = imp.validate_manifest_entry(bad_vurl, self.sample_rom)
        self.assertTrue(any("vendorUrl" in e for e in errs_branch), msg=errs_branch)

        userinfo_vurl = copy.deepcopy(self.sample_entry)
        userinfo_vurl["vendorUrl"] = f"https://user:pass@github.com/developing-today-vendored/chip8Archive/blob/{imp.VENDOR_REVISION}/roms/{self.sample_id}.ch8"
        errs_userinfo = imp.validate_manifest_entry(userinfo_vurl, self.sample_rom)
        self.assertTrue(any("userinfo" in e for e in errs_userinfo), msg=errs_userinfo)

        for label, bad_url in (
            ("dot-segment", f"https://github.com/developing-today-vendored/chip8Archive/blob/{imp.VENDOR_REVISION}/../../../../evil/repo/blob/develop/roms/{self.sample_id}.ch8"),
            ("encoded-dot-segment", f"https://github.com/developing-today-vendored/chip8Archive/blob/{imp.VENDOR_REVISION}/%2e%2e/roms/{self.sample_id}.ch8"),
            ("trailing-dot-host", f"https://github.com./developing-today-vendored/chip8Archive/tree/develop/{imp.VENDOR_REVISION}"),
            ("raw-github-branch", f"https://raw.githubusercontent.com/developing-today-vendored/chip8Archive/develop/{imp.VENDOR_REVISION}/roms/{self.sample_id}.ch8"),
            ("embedded-newline", f"https://github.com/developing-today-vendored/chip8Archive/blob/{imp.VENDOR_REVISION}/roms/{self.sample_id}.ch8\nInjected"),
        ):
            with self.subTest(vendor_url_case=label):
                bad_entry = copy.deepcopy(self.sample_entry)
                bad_entry["vendorUrl"] = bad_url
                errs = imp.validate_manifest_entry(bad_entry, self.sample_rom)
                self.assertTrue(errs, msg=f"expected rejection for {label}: {bad_url}")

        nl_rev = copy.deepcopy(self.sample_entry)
        nl_rev["vendorRevision"] = f"{imp.VENDOR_REVISION}\n"
        self.assertTrue(imp.validate_manifest_entry(nl_rev, self.sample_rom))

        nl_up_url = copy.deepcopy(self.sample_entry)
        nl_up_url["upstreamUrl"] = f"{self.sample_entry['upstreamUrl']}\nInjected"
        self.assertTrue(imp.validate_manifest_entry(nl_up_url, self.sample_rom))

    def test_board_id_validation_accepts_canonical_and_rejects_invalid(self) -> None:
        """Oracle (cartridge-manifest/v1 boardId): canonical boardId passes; mismatched/malformed values fail closed."""
        valid = copy.deepcopy(self.sample_entry)
        self.assertEqual(imp.validate_manifest_entry(valid, self.sample_rom), [])

        without_board = copy.deepcopy(self.sample_entry)
        without_board.pop("boardId", None)
        self.assertEqual(imp.validate_manifest_entry(without_board, self.sample_rom), [])

        bad_cases = (
            ("non-string", 123),
            ("empty", ""),
            ("bad-prefix", "cart:chip8:1dcell"),
            ("wrong-system", f"system:xochip:cart:{self.sample_entry['cartridgeId'].split('/', 1)[1]}"),
            ("wrong-slug", f"system:{self.sample_entry['profileId']}:cart:other-game"),
            ("uppercase", f"system:{self.sample_entry['profileId']}:cart:UPPER"),
            ("overlong", "system:chip8:cart:" + ("a" * 60)),
            ("newline", f"{self.sample_entry['boardId']}\n"),
        )
        for label, bad_val in bad_cases:
            with self.subTest(board_id_case=label):
                bad_entry = copy.deepcopy(self.sample_entry)
                bad_entry["boardId"] = bad_val
                errs = imp.validate_manifest_entry(bad_entry, self.sample_rom)
                self.assertTrue(
                    any("boardId" in e for e in errs),
                    msg=f"expected boardId error for {label}={bad_val!r}, got {errs}",
                )


class TestChip8HostOverlay(unittest.TestCase):
    """Oracle: overlay identity and both ROM digests must match the shipped archive bytes."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.manifest = imp.read_regular_json(imp.DEFAULT_MANIFEST)
        cls.cartridge = cls.manifest["cartridges"][0]
        rom_id = imp.extract_upstream_id(cls.cartridge["upstreamUrl"])
        assert rom_id is not None
        cls.rom = imp.read_regular_bytes(imp.DEFAULT_ROMS_DIR / f"{rom_id}.ch8")
        cls.binding = {
            "sha256": imp.sha256_hex(cls.rom),
            "gitBlobSha1": imp.git_blob_sha1(cls.rom),
        }
        schema_path = SCRIPT_DIR.parent / "overlays" / "host-overlay.schema.json"
        cls.schema = imp.read_regular_json(schema_path)
        jsonschema.Draft202012Validator.check_schema(cls.schema)
        cls.schema_validator = jsonschema.Draft202012Validator(cls.schema)

    def envelope(self, entry: dict | None = None) -> dict:
        return {
            "schema": overlay.SCHEMA_ID,
            "entries": [
                entry
                or {
                    "cartridgeId": self.cartridge["cartridgeId"],
                    "profileId": self.cartridge["profileId"],
                    "romBinding": copy.deepcopy(self.binding),
                }
            ],
        }

    def full_entry(self) -> dict:
        return {
            "cartridgeId": self.cartridge["cartridgeId"],
            "profileId": self.cartridge["profileId"],
            "romBinding": copy.deepcopy(self.binding),
            "controls": {
                "mappings": [
                    {
                        "source": "keypad",
                        "action": "move-left",
                        "key": "4",
                        "label": "Move left",
                        "holdRepeatMs": 120,
                    },
                    {"source": "touch", "action": "aim", "pullDistancePx": 18},
                    {"source": "joystick", "action": "fire", "holdRepeatMs": 80},
                ],
                "keyLabels": {"4": "Move left", "5": "Fire"},
            },
            "autoHints": [
                {
                    "id": "first-frame",
                    "text": "Use the touch ring to steer.",
                    "when": {"kind": "frame-count-at-least", "value": 1},
                }
            ],
            "graphLinks": [
                {"target": "documentation", "id": "chip8/input", "label": "Input guide"}
            ],
            "achievements": [
                {
                    "id": "first-tone",
                    "title": "First tone",
                    "when": {"kind": "sound-active", "value": True},
                }
            ],
            "saveAnnotations": [
                {
                    "id": "practice",
                    "label": "Practice run",
                    "profileId": self.cartridge["profileId"],
                    "tags": ["practice", "first-run"],
                }
            ],
        }

    def test_overlay_schema_is_versioned_separately_from_the_cartridge_manifest(self) -> None:
        schema_path = SCRIPT_DIR.parent / "overlays" / "host-overlay.schema.json"
        schema = imp.read_regular_json(schema_path)
        self.assertEqual(overlay.SCHEMA_ID, schema["$id"])
        self.assertEqual(overlay.SCHEMA_ID, schema["properties"]["schema"]["const"])
        self.assertNotEqual("id.cartridge-manifest/v1", schema["$id"])

    def test_minimal_envelope_binds_exact_cartridge_and_rom_bytes(self) -> None:
        """Oracle: the JSON Schema and ROM-binding validator accept a minimal exact binding."""
        envelope = self.envelope()
        errors = overlay.validate_overlay(
            envelope, self.manifest, imp.DEFAULT_ROMS_DIR
        )
        self.schema_validator.validate(envelope)
        self.assertEqual([], errors, msg=errors)

    def test_full_envelope_accepts_host_only_metadata(self) -> None:
        """Oracle: every declared host metadata family accepts its documented strict shape."""
        entry = self.full_entry()
        envelope = self.envelope(entry)
        errors = overlay.validate_overlay(
            envelope, self.manifest, imp.DEFAULT_ROMS_DIR
        )
        self.schema_validator.validate(envelope)
        self.assertEqual([], errors, msg=errors)

    def test_generated_unknown_properties_fail_closed_at_each_object_depth(self) -> None:
        """Oracle: strict envelope objects reject generated undeclared fields at every nesting level."""
        rng = random.Random(35853)
        base = self.envelope(self.full_entry())
        locations = (
            ("envelope", ()),
            ("entry", ("entries", 0)),
            ("romBinding", ("entries", 0, "romBinding")),
            ("controls", ("entries", 0, "controls")),
            ("control mapping", ("entries", 0, "controls", "mappings", 0)),
            ("keyLabels", ("entries", 0, "controls", "keyLabels")),
            ("AutoHints", ("entries", 0, "autoHints", 0)),
            ("AutoHints predicate", ("entries", 0, "autoHints", 0, "when")),
            ("graph link", ("entries", 0, "graphLinks", 0)),
            ("achievement", ("entries", 0, "achievements", 0)),
            ("achievement predicate", ("entries", 0, "achievements", 0, "when")),
            ("save annotation", ("entries", 0, "saveAnnotations", 0)),
        )
        for sample_index in range(2048):
            label, path = locations[sample_index % len(locations)]
            with self.subTest(location=label, sample=sample_index):
                candidate = copy.deepcopy(base)
                target = candidate
                for part in path:
                    target = target[part]
                target[f"unexpected_{rng.getrandbits(32):08x}"] = rng.choice(
                    [None, 0, "extra", [], {"nested": True}]
                )
                errors = overlay.validate_overlay(
                    candidate, self.manifest, imp.DEFAULT_ROMS_DIR
                )
                with self.assertRaises(jsonschema.ValidationError):
                    self.schema_validator.validate(candidate)
                self.assertTrue(errors, msg=f"accepted unknown field at {label}")

    def test_keypad_mapping_requires_a_key(self) -> None:
        """Oracle: a keypad control cannot bind an action without a CHIP-8 key."""
        entry = {
            "cartridgeId": self.cartridge["cartridgeId"],
            "profileId": self.cartridge["profileId"],
            "romBinding": copy.deepcopy(self.binding),
            "controls": {"mappings": [{"source": "keypad", "action": "fire"}]},
        }
        errors = overlay.validate_overlay(
            self.envelope(entry), self.manifest, imp.DEFAULT_ROMS_DIR
        )
        with self.assertRaises(jsonschema.ValidationError):
            self.schema_validator.validate(self.envelope(entry))
        self.assertTrue(any("key is required" in error for error in errors), errors)

    def test_whitespace_only_action_is_rejected_by_the_schema_validator(self) -> None:
        """Oracle: host control actions must contain a non-whitespace label."""
        entry = self.full_entry()
        entry["controls"]["mappings"][0]["action"] = "   "
        errors = overlay.validate_overlay(
            self.envelope(entry), self.manifest, imp.DEFAULT_ROMS_DIR
        )
        with self.assertRaises(jsonschema.ValidationError):
            self.schema_validator.validate(self.envelope(entry))
        self.assertTrue(any("action must be a non-empty string" in error for error in errors), errors)

    def test_pull_distance_only_applies_to_touch_mappings(self) -> None:
        """Oracle: pull-distance geometry is defined only for touch input."""
        entry = {
            "cartridgeId": self.cartridge["cartridgeId"],
            "profileId": self.cartridge["profileId"],
            "romBinding": copy.deepcopy(self.binding),
            "controls": {
                "mappings": [
                    {"source": "joystick", "action": "aim", "pullDistancePx": 12}
                ]
            },
        }
        errors = overlay.validate_overlay(
            self.envelope(entry), self.manifest, imp.DEFAULT_ROMS_DIR
        )
        with self.assertRaises(jsonschema.ValidationError):
            self.schema_validator.validate(self.envelope(entry))
        self.assertTrue(any("only valid for touch" in error for error in errors), errors)

    def test_schema_and_python_validator_share_the_frame_count_upper_bound(self) -> None:
        """Oracle: the model and validator reject frame counts outside the same integer domain."""
        entry = self.full_entry()
        entry["autoHints"][0]["when"]["value"] = 2**31
        envelope = self.envelope(entry)
        with self.assertRaises(jsonschema.ValidationError):
            self.schema_validator.validate(envelope)
        errors = overlay.validate_overlay(envelope, self.manifest, imp.DEFAULT_ROMS_DIR)
        self.assertTrue(any("integer from 0 through 2147483647" in error for error in errors), errors)

    def test_unknown_cartridge_id_is_rejected(self) -> None:
        entry = {
            "cartridgeId": "chip8/not-in-the-archive",
            "profileId": self.cartridge["profileId"],
            "romBinding": copy.deepcopy(self.binding),
        }
        envelope = self.envelope(entry)
        self.schema_validator.validate(envelope)
        errors = overlay.validate_overlay(envelope, self.manifest, imp.DEFAULT_ROMS_DIR)
        self.assertTrue(any("unknown cartridgeId" in error for error in errors), errors)

    def test_sha256_mismatch_is_rejected_against_archive_bytes(self) -> None:
        binding = copy.deepcopy(self.binding)
        binding["sha256"] = "0" * 64
        entry = {
            "cartridgeId": self.cartridge["cartridgeId"],
            "profileId": self.cartridge["profileId"],
            "romBinding": binding,
        }
        envelope = self.envelope(entry)
        self.schema_validator.validate(envelope)
        errors = overlay.validate_overlay(envelope, self.manifest, imp.DEFAULT_ROMS_DIR)
        self.assertTrue(any("sha256 mismatch" in error for error in errors), errors)

    def test_git_blob_sha1_mismatch_is_rejected_against_archive_bytes(self) -> None:
        binding = copy.deepcopy(self.binding)
        binding["gitBlobSha1"] = "0" * 40
        entry = {
            "cartridgeId": self.cartridge["cartridgeId"],
            "profileId": self.cartridge["profileId"],
            "romBinding": binding,
        }
        envelope = self.envelope(entry)
        self.schema_validator.validate(envelope)
        errors = overlay.validate_overlay(envelope, self.manifest, imp.DEFAULT_ROMS_DIR)
        self.assertTrue(any("gitBlobSha1 mismatch" in error for error in errors), errors)

    def test_archive_identity_binding_holds_for_all_76_roms(self) -> None:
        """Oracle: each checked-in manifest identity accepts only the two digests of its exact ROM bytes."""
        cartridges = self.manifest["cartridges"]
        self.assertEqual(76, len(cartridges), msg="the binding corpus must cover all 76 shipped ROMs")
        for cartridge in cartridges:
            with self.subTest(cartridge_id=cartridge["cartridgeId"]):
                rom_id = imp.extract_upstream_id(cartridge["upstreamUrl"])
                self.assertIsNotNone(rom_id)
                rom = imp.read_regular_bytes(imp.DEFAULT_ROMS_DIR / f"{rom_id}.ch8")
                binding = {
                    "sha256": imp.sha256_hex(rom),
                    "gitBlobSha1": imp.git_blob_sha1(rom),
                }
                entry = {
                    "cartridgeId": cartridge["cartridgeId"],
                    "profileId": cartridge["profileId"],
                    "romBinding": binding,
                }
                errors = overlay.validate_overlay(
                    self.envelope(entry), self.manifest, imp.DEFAULT_ROMS_DIR
                )
                self.assertEqual([], errors, msg=errors)

                bad_binding = copy.deepcopy(binding)
                first = "0" if bad_binding["sha256"][0] != "0" else "1"
                bad_binding["sha256"] = first + bad_binding["sha256"][1:]
                entry["romBinding"] = bad_binding
                mismatch = overlay.validate_overlay(
                    self.envelope(entry), self.manifest, imp.DEFAULT_ROMS_DIR
                )
                self.assertTrue(any("sha256 mismatch" in error for error in mismatch), mismatch)

    def test_duplicate_cartridge_overlay_is_rejected(self) -> None:
        entry = {
            "cartridgeId": self.cartridge["cartridgeId"],
            "profileId": self.cartridge["profileId"],
            "romBinding": copy.deepcopy(self.binding),
        }
        envelope = self.envelope(entry)
        envelope["entries"].append(copy.deepcopy(entry))
        errors = overlay.validate_overlay(
            envelope, self.manifest, imp.DEFAULT_ROMS_DIR
        )
        self.assertTrue(any("duplicate cartridgeId" in error for error in errors), errors)


if __name__ == "__main__":
    unittest.main()
