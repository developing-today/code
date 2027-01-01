#!/usr/bin/env python3
"""Unit tests for pkgs/id/scripts/reconcile_roc_arcade_catalog.py.

Oracles:
  - Zero-loss count oracle: #28437 canonical inventory has exactly 1,214 numbered
    entries (#1..#1214) + 199 Line-48 tags (T1..T199 from #28438) = 1,413 total.
  - #28451 hardware targets oracle: entries #646..#793 (exact count 148) must all
    classify as `platform-target` and appear verbatim in platforms/HARDWARE_TARGETS.md.
  - Repository ground-truth oracle: every `implemented:<slug>` and `closest_roc_apps`
    slug exists at `pkgs/id/apps/<slug>/app.toml`, every `vm-supported:<systemId>` and
    hardware `vm_adapters` entry exists in `pkgs/id-explorer/platforms/system-registry.mjs`,
    and every tag token exists in `pkgs/id-explorer/src/app-metadata.json`.
  - Operator Script Argument Contract (#3352) oracle: unknown flags, stray positionals,
    abbreviated flags, conflicting modes, and unexpected flag values exit with code 2
    before performing any writes.
"""

from __future__ import annotations

import copy
import json
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import reconcile_roc_arcade_catalog as mod  # noqa: E402

SCRIPT_PATH = SCRIPT_DIR / "reconcile_roc_arcade_catalog.py"


class ReconcileRocArcadeCatalogTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.repo_state = mod.scan_repo_state()
        cls.crosswalk = mod.build_reconciliation(cls.repo_state)
        cls.hardware_md = mod.render_hardware_targets_md(cls.crosswalk)
        cls.crosswalk_md = mod.render_crosswalk_md(cls.crosswalk)

    def test_zero_loss_1413_count_and_contiguous_ids(self) -> None:
        """Oracle: exact 1,413 total = 1,214 numbered (#1..#1214) + 199 tags (T1..T199)."""
        summary = self.crosswalk["summary"]
        self.assertEqual(summary["numbered_entries"], 1214)
        self.assertEqual(summary["tag_entries"], 199)
        self.assertEqual(summary["total_entries"], 1413)
        self.assertEqual(len(self.crosswalk["entries"]), 1214)
        self.assertEqual(len(self.crosswalk["tags"]), 199)

        num_ids = [e["numeric_id"] for e in self.crosswalk["entries"]]
        self.assertEqual(num_ids, list(range(1, 1215)))

        tag_ids = [t["numeric_id"] for t in self.crosswalk["tags"]]
        self.assertEqual(tag_ids, list(range(1, 200)))

        # Bucket totals must sum exactly to 1,413 with zero leakage.
        buckets = summary["buckets"]
        self.assertEqual(sum(buckets.values()), 1413)
        numbered_bucket_sum = (
            buckets["implemented"]
            + buckets["vm-supported"]
            + buckets["platform-target"]
            + buckets["alias-of"]
            + buckets["reference-ip"]
            + buckets["planned-original"]
        )
        self.assertEqual(numbered_bucket_sum, 1214)
        self.assertEqual(buckets["tag-present"] + buckets["tag-mapped"], 199)

        # Per-issue totals across #28438 + Sets 1..10 must also sum to 1,413.
        per_issue = self.crosswalk["per_issue"]
        self.assertEqual(len(per_issue), 11)
        self.assertEqual(sum(info["total"] for info in per_issue.values()), 1413)
        for info in per_issue.values():
            self.assertEqual(sum(info["buckets"].values()), info["total"])

    def test_148_hardware_targets_complete_and_verified(self) -> None:
        """Oracle: all 148 entries #646..#793 from #28451 classify as platform-target and render in HARDWARE_TARGETS.md."""
        hw_entries = [e for e in self.crosswalk["entries"] if e["bucket"] == "platform-target"]
        self.assertEqual(len(hw_entries), 148)
        self.assertEqual(self.crosswalk["summary"]["hardware_targets_count"], 148)
        self.assertEqual([e["numeric_id"] for e in hw_entries], list(range(646, 794)))

        system_id_set = self.repo_state["system_id_set"]
        for entry in hw_entries:
            self.assertEqual(entry["issue"], 28451)
            self.assertTrue(entry["hardware_class"])
            self.assertTrue(entry["era"])
            self.assertTrue(entry["display"])
            self.assertTrue(entry["inputs"])
            self.assertTrue(entry["roc_hosts"])
            self.assertTrue(entry["compat_issues"])
            self.assertTrue(entry["notes"])
            for vm in entry["vm_adapters"]:
                self.assertIn(vm, system_id_set)
            self.assertIn(f"`{entry['entry_id']}`", self.hardware_md)
            self.assertIn(entry["verbatim"].replace("|", "\\|"), self.hardware_md)

    def test_implemented_and_vm_supported_references_exist_in_repo(self) -> None:
        """Oracle: every implemented:<slug>, closest_roc_apps, and vm-supported:<systemId> exists on disk."""
        apps = self.repo_state["apps"]
        system_ids = self.repo_state["system_id_set"]

        implemented = [e for e in self.crosswalk["entries"] if e["bucket"] == "implemented"]
        vm_supported = [e for e in self.crosswalk["entries"] if e["bucket"] == "vm-supported"]
        self.assertGreater(len(implemented), 0)
        self.assertGreaterEqual(len(vm_supported), 2)

        for entry in implemented:
            slug = entry["classification"].split(":", 1)[1]
            self.assertIn(slug, apps)
            self.assertTrue((mod.APPS_DIR / slug / "app.toml").is_file())

        for entry in vm_supported:
            sid = entry["classification"].split(":", 1)[1]
            self.assertIn(sid, system_ids)

        # Spot check flagship VM and alias/reference classifications.
        by_id = {e["numeric_id"]: e for e in self.crosswalk["entries"]}
        self.assertEqual(by_id[862]["classification"], "vm-supported:pico8")
        self.assertEqual(by_id[863]["classification"], "vm-supported:tic80")
        self.assertEqual(by_id[30]["classification"], "alias-of:#29")
        self.assertEqual(by_id[41]["classification"], "implemented:sokoban")
        self.assertEqual(by_id[13]["classification"], "reference-ip")  # Minecraft
        self.assertEqual(by_id[144]["classification"], "reference-ip")  # Cairn climbing game != cairn board game

        errors = mod.validate_invariants(self.crosswalk, self.repo_state, self.hardware_md)
        self.assertEqual(errors, [])

    def test_dynamic_auto_upgrade_and_invariant_failure_detection(self) -> None:
        """Oracle: adding a planned app slug dynamically upgrades planned-original -> implemented; invalid refs fail validate_invariants."""
        with tempfile.TemporaryDirectory() as tmp:
            apps_dir = Path(tmp) / "apps"
            # Seed a synthetic app matching planned-original #28 ('space-evolution')
            se_dir = apps_dir / "space-evolution"
            se_dir.mkdir(parents=True)
            (se_dir / "app.toml").write_text(
                '[app]\nname = "Space Evolution"\nsummary = "Synthetic test app"\n[program]\nkind = "roc-world"\n',
                encoding="utf-8",
            )
            state = mod.scan_repo_state(apps_dir=apps_dir)
            cw = mod.build_reconciliation(state)
            by_id = {e["numeric_id"]: e for e in cw["entries"]}
            self.assertEqual(by_id[28]["classification"], "implemented:space-evolution")
            # Missing sokoban in the empty temp dir degrades cleanly to planned-original rather than invalid implemented.
            self.assertEqual(by_id[41]["classification"], "planned-original:sokoban")
            self.assertEqual(mod.validate_invariants(cw, state, mod.render_hardware_targets_md(cw)), [])

        # Inject a broken implemented:<slug> and broken vm-supported:<systemId> and ensure validator rejects both.
        broken = copy.deepcopy(self.crosswalk)
        broken["entries"][0]["classification"] = "implemented:nonexistent-fake-app-slug"
        broken["entries"][0]["bucket"] = "implemented"
        broken["entries"][1]["classification"] = "vm-supported:nonexistent-fake-vm"
        broken["entries"][1]["bucket"] = "vm-supported"
        errs = mod.validate_invariants(broken, self.repo_state, self.hardware_md)
        self.assertTrue(any("nonexistent-fake-app-slug" in e for e in errs))
        self.assertTrue(any("nonexistent-fake-vm" in e for e in errs))

    def test_cli_argument_contract_3352_rejects_bad_args_with_exit_2(self) -> None:
        """Oracle (#3352): unknown flags, stray positionals, abbreviations, and bad flag values exit 2 naming offending arg."""
        watched_files = (
            mod.OUT_CROSSWALK_JSON,
            mod.OUT_CROSSWALK_MD,
            mod.OUT_HARDWARE_TARGETS_MD,
        )
        before_bytes = {p: p.read_bytes() for p in watched_files}
        bad_cases = [
            (["--unknown-flag"], "--unknown-flag"),
            (["--check", "stray_positional"], "stray_positional"),
            (["--check=yes"], "--check=yes"),
            (["--write=1"], "--write=1"),
            (["--json=1"], "--json=1"),
            (["--help=1"], "--help=1"),
            (["-h=1"], "-h=1"),
            (["--che"], "--che"),
            (["--write", "--check"], "--check"),
            (["--"], "--"),
            (["--check", "--"], "--"),
            (["--", "stray"], "stray"),
            (["--", "--help"], "--help"),
            (["--help", "--bogus"], "--bogus"),
            (["--bogus", "--help"], "--bogus"),
            (["-h", "--bogus"], "--bogus"),
            (["--bogus", "-h"], "--bogus"),
            (["--help", "stray"], "stray"),
            (["--help", "--write", "--check"], "not allowed with argument"),
            (["--write", "--check", "--help"], "not allowed with argument"),
            (["--help", "--"], "--"),
            ([], "required"),
        ]
        for argv, expected_token in bad_cases:
            proc = subprocess.run(
                [sys.executable, "-I", str(SCRIPT_PATH), *argv],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                proc.returncode,
                2,
                f"Expected exit code 2 for argv={argv!r}, got {proc.returncode}; stderr={proc.stderr!r}",
            )
            self.assertEqual(
                proc.stdout,
                "",
                f"Expected empty stdout for invalid argv={argv!r}, got stdout={proc.stdout!r}",
            )
            self.assertIn(expected_token, proc.stderr)

        # Standalone --help and -h exit 0 cleanly with empty stderr.
        for help_flag in ("--help", "-h"):
            help_proc = subprocess.run(
                [sys.executable, "-I", str(SCRIPT_PATH), help_flag],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(help_proc.returncode, 0, msg=f"{help_flag} stderr={help_proc.stderr!r}")
            self.assertEqual(help_proc.stderr, "")
            self.assertIn("--check", help_proc.stdout)
            self.assertIn("--write", help_proc.stdout)

        for p, expected in before_bytes.items():
            self.assertEqual(p.read_bytes(), expected, msg=f"{p} was unexpectedly modified")

    def test_treefmt_preserves_generated_files(self) -> None:
        """Oracle: scheduled formatting must leave each byte-checked output to its generator."""
        treefmt = tomllib.loads((mod.REPO_ROOT / "treefmt.toml").read_text(encoding="utf-8"))
        outputs = (mod.OUT_CROSSWALK_JSON, mod.OUT_CROSSWALK_MD, mod.OUT_HARDWARE_TARGETS_MD)
        for output in outputs:
            path = output.relative_to(mod.REPO_ROOT).as_posix()
            with self.subTest(path=path):
                self.assertIn(path, treefmt["global"]["excludes"])

    def test_check_mode_cli_passes_and_matches_on_disk_files(self) -> None:
        """Oracle: --check --json exits 0 and verifies on-disk JSON/MD/HARDWARE_TARGETS match generated bytes."""
        proc = subprocess.run(
            [sys.executable, "-I", str(SCRIPT_PATH), "--check", "--json"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, f"--check failed: stderr={proc.stderr}\nstdout={proc.stdout}")
        payload = json.loads(proc.stdout)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["errors"], [])
        self.assertEqual(payload["summary"]["total_entries"], 1413)
        self.assertEqual(payload["summary"]["numbered_entries"], 1214)
        self.assertEqual(payload["summary"]["tag_entries"], 199)
        self.assertEqual(payload["summary"]["hardware_targets_count"], 148)


if __name__ == "__main__":
    unittest.main()
