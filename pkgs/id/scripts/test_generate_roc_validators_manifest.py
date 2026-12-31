#!/usr/bin/env python3
"""Unit tests for pkgs/id/scripts/generate_roc_validators_manifest.py."""

from __future__ import annotations

import json
import subprocess
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
SCRIPT_PATH = Path(__file__).resolve().parent / "generate_roc_validators_manifest.py"
MANIFEST_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "roc-validators-manifest.json"


class GenerateRocValidatorsManifestTest(unittest.TestCase):
    def test_cli_argument_contract_3352_rejects_bad_args_with_exit_2(self) -> None:
        before_bytes = MANIFEST_PATH.read_bytes()
        bad_cases = [
            ([], "--write --check"),
            (["--json"], "--write --check"),
            (["--bogus-flag"], "--bogus-flag"),
            (["--unknown-flag"], "--unknown-flag"),
            (["stray-positional"], "stray-positional"),
            (["--check", "stray-positional"], "stray-positional"),
            (["-x"], "-x"),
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
        self.assertEqual(MANIFEST_PATH.read_bytes(), before_bytes)

    def test_check_mode_cli_and_schema_invariants(self) -> None:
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

        doc = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
        self.assertEqual(doc["schema"], "id.roc-validators-manifest/v1")
        summary = doc["summary"]
        apps = doc["apps"]

        self.assertEqual(summary["totalApps"], len(apps))
        self.assertEqual(summary["totalApps"], 394)
        self.assertEqual(summary["gamesTotal"], 242)
        self.assertEqual(summary["gamesWithAppResult"], 242)
        self.assertGreaterEqual(summary["scoredSimulations"], 7)
        self.assertEqual(
            summary["scoringApps"] + summary["nonScoringApps"],
            summary["totalApps"],
        )
        self.assertEqual(list(apps.keys()), sorted(apps.keys()))

        for app_id, entry in apps.items():
            self.assertEqual(entry["appId"], app_id)
            if entry["category"] == "game":
                self.assertTrue(entry["scoring"], f"{app_id} must be scoring=True")
                self.assertTrue(entry["hasAppResult"], f"{app_id} must have hasAppResult=True")
                self.assertIsNotNone(entry["resultKind"], f"{app_id} missing resultKind")
                self.assertIn(entry["direction"], ("higher_is_better", "lower_is_better"))
                self.assertTrue(entry["terminalOutcomes"], f"{app_id} missing terminalOutcomes")
            elif entry["category"] in ("utility", "tool", "social"):
                self.assertFalse(entry["scoring"], f"{app_id} ({entry['category']}) must be scoring=False")
                self.assertIsNone(entry["metric"])
                self.assertIsNone(entry["direction"])
                self.assertIsNone(entry["maxScore"])
                self.assertEqual(entry["terminalOutcomes"], [])
                self.assertEqual(entry["richMetrics"], [])

    def test_wave15_and_newly_wired_games_rich_metrics(self) -> None:
        doc = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
        apps = doc["apps"]

        apex = apps["apex-chrono"]
        self.assertTrue(apex["scoring"])
        self.assertEqual(apex["resultKind"], "time_trial")
        self.assertEqual(apex["metric"], "best_lap_ms")
        self.assertEqual(apex["direction"], "lower_is_better")
        for m in ("laps", "best_lap_ms", "splits_ms"):
            self.assertIn(m, apex["richMetrics"])

        citadel = apps["citadel-duel"]
        self.assertTrue(citadel["scoring"])
        self.assertEqual(citadel["resultKind"], "match")
        for m in ("kills", "deaths", "assists", "opponent_elo"):
            self.assertIn(m, citadel["richMetrics"])

        beat = apps["beat-cascade"]
        self.assertTrue(beat["scoring"])
        self.assertEqual(beat["resultKind"], "score")
        for m in ("accuracy_bps", "max_combo", "perfects"):
            self.assertIn(m, beat["richMetrics"])

        combo = apps["combo-forge"]
        self.assertTrue(combo["scoring"])
        self.assertEqual(combo["resultKind"], "match")
        self.assertIn("opponent_elo", combo["richMetrics"])

        starfall = apps["starfall-barrage"]
        self.assertTrue(starfall["scoring"])
        self.assertEqual(starfall["resultKind"], "score")
        self.assertIn("grazes", starfall["richMetrics"])

        hyper = apps["hyperfold-maze"]
        self.assertTrue(hyper["scoring"])
        self.assertEqual(hyper["resultKind"], "completion")
        self.assertIn("moves", hyper["richMetrics"])

        for newly_wired in ("aurora-reach", "bridge", "codenames", "harbor-hex", "hnefatafl"):
            row = apps[newly_wired]
            self.assertTrue(row["scoring"], newly_wired)
            self.assertTrue(row["hasAppResult"], newly_wired)
            self.assertTrue(row["hasLeaderboardEligible"], newly_wired)

        self.assertFalse(apps["notes-wall"]["scoring"])
        self.assertEqual(apps["notes-wall"]["category"], "tool")


if __name__ == "__main__":
    unittest.main()
