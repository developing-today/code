#!/usr/bin/env python3
"""Unit, integration, and property tests for `scripts/seed_delivery_baselines.py`.

Each test names its oracle per `doc/agents/testing-doctrine.md`.
Run with: `python3 -I scripts/test_seed_delivery_baselines.py -v`
"""

from __future__ import annotations

import json
import random
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT = REPO_ROOT / "scripts" / "seed_delivery_baselines.py"
REAL_REGISTRY = REPO_ROOT / "deploy" / "units.json"
REAL_WORKERS = REPO_ROOT / "pm-stack" / "platform" / "workers.json"

sys.path.insert(0, str(REPO_ROOT / "scripts"))
import seed_delivery_baselines as sdb  # noqa: E402

RE_SHA40 = re.compile(r"^[0-9a-f]{40}$")


def _sha(char: str) -> str:
    return char * 40


def _registry(units: list[tuple[str, str, list[dict] | None]]) -> dict:
    out = []
    for uid, kind, live in units:
        out.append(
            {
                "id": uid,
                "kind": kind,
                "live_resources": live if live is not None else [],
            }
        )
    return {"schema": "deploy-units/v1", "units": out}


def _ledger(
    units: dict | None = None,
    *,
    ledger_tip: str | None = None,
    generated_at: str | None = None,
    diagnostics: list | None = None,
) -> dict:
    doc: dict = {
        "schema": "deploy-records/v1",
        "units": units if units is not None else {},
    }
    if ledger_tip is not None:
        doc["ledger_tip"] = ledger_tip
    if generated_at is not None:
        doc["generated_at"] = generated_at
    if diagnostics is not None:
        doc["diagnostics"] = diagnostics
    return doc


def _write_json(path: Path, obj: object) -> Path:
    path.write_text(json.dumps(obj, indent=2), encoding="utf-8")
    return path


class TestSeedDeliveryBaselines(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.tmp = Path(self._tmp.name)
        self.addCleanup(self._tmp.cleanup)

    def _run_cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT), *args],
            text=True,
            capture_output=True,
            check=False,
        )

    def _minimal_files(self) -> tuple[Path, Path, Path, Path]:
        reg = _write_json(
            self.tmp / "units.json", _registry([("alpha", "worker", None)])
        )
        wj = _write_json(
            self.tmp / "workers.json",
            {"checked": "2026-11-23", "workers": []},
        )
        ledger = _write_json(self.tmp / "ledger.json", _ledger())
        out = self.tmp / "out.json"
        return reg, wj, ledger, out

    def test_strict_arg_rejection_writes_zero_files(self) -> None:
        """Oracle: #3352 strict CLI rejects unknown/duplicate/empty/abbrev/positional args with exit 2 and writes no output file."""
        reg, wj, ledger, out = self._minimal_files()
        base = [
            "--registry",
            str(reg),
            "--workers-json",
            str(wj),
            "--ledger-records",
            str(ledger),
            "--out",
            str(out),
        ]
        bad_invocations = [
            [*base, "--unknown-flag"],
            [*base, "--reg", str(reg)],  # abbreviated flag
            [*base, "stray-positional"],
            [*base, "--registry", str(reg)],  # duplicate flag
            [
                "--registry",
                "",
                "--workers-json",
                str(wj),
                "--ledger-records",
                str(ledger),
                "--out",
                str(out),
            ],
            [
                "--registry",
                str(reg),
                "--workers-json",
                str(wj),
                "--ledger-records",
                str(ledger),
                "--releases-json",
                "   ",
                "--out",
                str(out),
            ],
            [
                "--registry",
                str(reg),
                "--workers-json",
                str(wj),
                "--ledger-records",
                str(ledger),
            ],  # missing required --out
            [
                "--registry",
                str(reg),
                "--workers-json",
                str(wj),
                "--ledger-records",
                str(ledger),
                "--out",
            ],  # valueless option
        ]
        for argv in bad_invocations:
            with self.subTest(argv=argv):
                res = self._run_cli(*argv)
                self.assertEqual(res.returncode, 2, res.stderr)
                self.assertFalse(
                    out.exists(), "output file must not be written on usage error"
                )

    def test_help_flag_exits_zero_without_writing(self) -> None:
        """Oracle: -h/--help exits 0 with usage text and creates no output."""
        res = self._run_cli("--help")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("--ledger-records", res.stdout)

    def test_ledger_wins_and_preserves_extra_fields_and_unknown_units(self) -> None:
        """Oracle: existing ledger last_released, last_attempt, future fields, unknown units, tip, generated_at, and diagnostics stay untouched."""
        reg = _registry(
            [
                ("svc-a", "worker", [{"type": "cf-worker", "id": "svc-a"}]),
                ("svc-b", "worker", [{"type": "cf-worker", "id": "svc-b"}]),
                ("fleet", "binary", []),
            ]
        )
        ledger_lr = {
            "sha": _sha("1"),
            "input_hash": "sha256:" + ("a" * 64),
            "tag": "svc-a/v1.2.3",
            "at": "2026-12-01T12:00:00Z",
            "future_field": "preserve-me",
        }
        ledger_att = {
            "sha": _sha("2"),
            "outcome": "failed",
            "batch": "batch-9",
            "at": "2026-12-02T12:00:00Z",
        }
        existing_diag = {
            "code": "ledger-tag-disagreement",
            "unit": "svc-a",
            "detail": "tag wins",
        }
        ledger = _ledger(
            {
                "svc-a": {"last_released": ledger_lr, "last_attempt": ledger_att},
                "svc-b": {"last_released": None, "last_attempt": ledger_att},
                "unregistered-legacy": {
                    "last_released": {"sha": _sha("3"), "tag": "legacy/v1"}
                },
                "fleet": {"last_released": {"sha": _sha("4"), "tag": "fleet/v9.9.9"}},
            },
            ledger_tip=_sha("f"),
            generated_at="2026-12-20T00:00:00Z",
            diagnostics=[existing_diag],
        )
        workers = {
            "checked": "2026-11-23",
            "workers": [
                {"name": "svc-a", "lastDeployedCommit": _sha("a")},
                {"name": "svc-b", "lastDeployedCommit": _sha("b")},
            ],
        }
        releases = [
            {
                "tag_name": "fleet/v10.0.0",
                "draft": False,
                "target_commitish": _sha("c"),
                "published_at": "2026-12-21T00:00:00Z",
            }
        ]
        result = sdb.seed_baselines(reg, workers, ledger, releases)

        self.assertEqual(result["schema"], "deploy-records/v1")
        self.assertEqual(result["ledger_tip"], _sha("f"))
        self.assertEqual(result["generated_at"], "2026-12-20T00:00:00Z")
        self.assertEqual(result["units"]["svc-a"]["last_released"], ledger_lr)
        self.assertEqual(result["units"]["svc-a"]["last_attempt"], ledger_att)
        self.assertEqual(result["units"]["svc-b"]["last_attempt"], ledger_att)
        self.assertEqual(
            result["units"]["svc-b"]["last_released"],
            {
                "sha": _sha("b"),
                "input_hash": None,
                "tag": "workers-json-baseline",
                "at": "2026-11-23T00:00:00Z",
            },
        )
        self.assertEqual(
            result["units"]["unregistered-legacy"]["last_released"],
            {"sha": _sha("3"), "tag": "legacy/v1"},
        )
        self.assertEqual(
            result["units"]["fleet"]["last_released"],
            {"sha": _sha("4"), "tag": "fleet/v9.9.9"},
        )
        self.assertEqual(result["diagnostics"][0], existing_diag)
        codes = [d["code"] for d in result["diagnostics"]]
        self.assertIn("baseline-seeded-workers-json", codes)
        self.assertIn("baseline-seeded-github-releases", codes)
        self.assertTrue(
            any(
                "seeded 1 baseline(s) from workers-json" in d["detail"]
                for d in result["diagnostics"]
            )
        )
        self.assertTrue(
            any(
                "seeded 0 baseline(s) from github-releases" in d["detail"]
                for d in result["diagnostics"]
            )
        )

    def test_invalid_shas_are_ignored(self) -> None:
        """Oracle: null, missing, short, uppercase, non-hex, and all-zero SHAs are never seeded (fleet-units is_valid_oid)."""
        reg = _registry(
            [(f"w{i}", "worker", None) for i in range(8)] + [("fleet", "binary", [])]
        )
        bad_values = [
            None,
            "",
            "abc123",
            "A" * 40,
            "g" * 40,
            "a" * 39,
            "a" * 41,
            "0" * 40,
        ]
        workers = {
            "checked": "2026-11-23",
            "workers": [
                {"name": f"w{i}", "lastDeployedCommit": val}
                for i, val in enumerate(bad_values)
            ],
        }
        releases = [
            {
                "tag_name": "fleet/v1.0.0",
                "draft": False,
                "target_commitish": "main",
                "published_at": "2026-12-21T00:00:00Z",
            },
            {
                "tag_name": "fleet/v0.9.0",
                "draft": False,
                "target_commitish": "A" * 40,
                "published_at": "2026-12-20T00:00:00Z",
            },
            {
                "tag_name": "fleet/v0.8.0",
                "draft": False,
                "target_commitish": "0" * 40,
                "published_at": "2026-12-19T00:00:00Z",
            },
        ]
        result = sdb.seed_baselines(reg, workers, _ledger(), releases)
        self.assertEqual(result["units"], {})

    def test_worker_name_normalization_prefers_worker_units(self) -> None:
        """Oracle: atlas-search -> atlas-search-worker, mcpx -> mcpx-worker (NOT binary mcpx), id-launchpad -> id-launchpad-worker (NOT android id-launchpad)."""
        reg = _registry(
            [
                (
                    "atlas-search-worker",
                    "worker",
                    [{"type": "cf-worker", "id": "atlas-search"}],
                ),
                ("mcpx", "binary", []),
                ("mcpx-worker", "worker", [{"type": "cf-worker", "id": "mcpx"}]),
                ("id-launchpad", "android", []),
                (
                    "id-launchpad-worker",
                    "worker",
                    [{"type": "cf-worker", "id": "id-launchpad"}],
                ),
                ("custom-live", "worker", [{"type": "cf-worker", "id": "live-name"}]),
            ]
        )
        workers = {
            "checked": "bad-date",
            "workers": [
                {"name": "atlas-search", "lastDeployedCommit": _sha("1")},
                {"name": "mcpx", "lastDeployedCommit": _sha("2")},
                {"name": "id-launchpad", "lastDeployedCommit": _sha("3")},
                {"name": "live-name", "lastDeployedCommit": _sha("4")},
            ],
        }
        result = sdb.seed_baselines(reg, workers, _ledger())
        self.assertEqual(
            sorted(result["units"]),
            [
                "atlas-search-worker",
                "custom-live",
                "id-launchpad-worker",
                "mcpx-worker",
            ],
        )
        self.assertNotIn("mcpx", result["units"])
        self.assertNotIn("id-launchpad", result["units"])
        self.assertEqual(
            result["units"]["atlas-search-worker"]["last_released"]["sha"], _sha("1")
        )
        self.assertEqual(
            result["units"]["mcpx-worker"]["last_released"]["sha"], _sha("2")
        )
        self.assertEqual(
            result["units"]["id-launchpad-worker"]["last_released"]["sha"], _sha("3")
        )
        self.assertEqual(
            result["units"]["custom-live"]["last_released"]["sha"], _sha("4")
        )
        self.assertEqual(
            result["units"]["atlas-search-worker"]["last_released"]["at"],
            "1970-01-01T00:00:00Z",
        )

    def test_releases_seeding_rules(self) -> None:
        """Oracle: skip drafts & invalid SHAs; prefer fleet/v* over newer fleet-static-*; map mcpx/v*, id-launchpad-v*, pm-console-android-v*."""
        reg = _registry(
            [
                ("fleet", "binary", []),
                ("id-launchpad", "android", []),
                ("pm-console-android", "android", []),
                ("mcpx", "binary", []),
                ("mcpx-worker", "worker", [{"type": "cf-worker", "id": "mcpx"}]),
            ]
        )
        releases = [
            {
                "tag_name": "fleet-static-20261221",
                "draft": False,
                "target_commitish": _sha("a"),
                "published_at": "2026-12-21T12:00:00Z",
            },
            {
                "tag_name": "fleet/v0.5.0",
                "draft": True,
                "target_commitish": _sha("b"),
                "published_at": "2026-12-22T00:00:00Z",
            },
            {
                "tag_name": "fleet/v0.4.0",
                "draft": False,
                "target_commitish": _sha("c"),
                "published_at": "2026-12-10T00:00:00Z",
            },
            {
                "tag_name": "fleet/v0.3.0",
                "draft": False,
                "target_commitish": _sha("d"),
                "published_at": "2026-12-01T00:00:00Z",
            },
            {
                "tag_name": "id-launchpad-v1.0.0",
                "draft": False,
                "target_commitish": _sha("e"),
                "created_at": "2026-12-15T00:00:00Z",
            },
            {
                "tag_name": "pm-console-android-v2.0.0",
                "draft": False,
                "target_commitish": _sha("f"),
                "published_at": None,
                "created_at": None,
            },
            {
                "tag_name": "mcpx/v0.1.0",
                "draft": False,
                "target_commitish": _sha("1"),
                "published_at": "2026-12-05T00:00:00Z",
            },
            {
                "tag_name": "mcpx/v0.2.0",
                "draft": False,
                "target_commitish": "refs/heads/main",  # invalid, must fall back to v0.1.0
                "published_at": "2026-12-20T00:00:00Z",
            },
        ]
        result = sdb.seed_baselines(
            reg, {"checked": "2026-11-23", "workers": []}, _ledger(), releases
        )
        self.assertEqual(
            result["units"]["fleet"]["last_released"],
            {
                "sha": _sha("c"),
                "input_hash": None,
                "tag": "fleet/v0.4.0",
                "at": "2026-12-10T00:00:00Z",
            },
        )
        self.assertEqual(
            result["units"]["id-launchpad"]["last_released"],
            {
                "sha": _sha("e"),
                "input_hash": None,
                "tag": "id-launchpad-v1.0.0",
                "at": "2026-12-15T00:00:00Z",
            },
        )
        self.assertEqual(
            result["units"]["pm-console-android"]["last_released"],
            {
                "sha": _sha("f"),
                "input_hash": None,
                "tag": "pm-console-android-v2.0.0",
                "at": "1970-01-01T00:00:00Z",
            },
        )
        self.assertEqual(
            result["units"]["mcpx"]["last_released"],
            {
                "sha": _sha("1"),
                "input_hash": None,
                "tag": "mcpx/v0.1.0",
                "at": "2026-12-05T00:00:00Z",
            },
        )
        self.assertNotIn("mcpx-worker", result["units"])

    def test_fleet_static_used_when_no_fleet_v_release(self) -> None:
        """Oracle: fleet-static-* seeds fleet when no valid non-draft fleet/v* release exists."""
        reg = _registry([("fleet", "binary", [])])
        releases = [
            {
                "tag_name": "fleet-static-1",
                "draft": False,
                "target_commitish": _sha("1"),
                "published_at": "2026-12-01T00:00:00Z",
            },
            {
                "tag_name": "fleet-static-2",
                "draft": False,
                "target_commitish": _sha("2"),
                "published_at": "2026-12-02T00:00:00Z",
            },
        ]
        result = sdb.seed_baselines(
            reg, {"checked": "2026-11-23", "workers": []}, _ledger(), releases
        )
        self.assertEqual(
            result["units"]["fleet"]["last_released"]["tag"], "fleet-static-2"
        )
        self.assertEqual(result["units"]["fleet"]["last_released"]["sha"], _sha("2"))

    def test_duplicate_ledger_unit_key_rejected(self) -> None:
        """Oracle: duplicate JSON key in ledger-records is rejected (exit 2) matching fleet-units."""
        reg, wj, _ledger_path, out = self._minimal_files()
        dup = self.tmp / "dup-ledger.json"
        dup.write_text(
            '{"schema":"deploy-records/v1","units":{"a":{},"a":{}}}', encoding="utf-8"
        )
        res = self._run_cli(
            "--registry",
            str(reg),
            "--workers-json",
            str(wj),
            "--ledger-records",
            str(dup),
            "--out",
            str(out),
        )
        self.assertEqual(res.returncode, 2, res.stderr)
        self.assertFalse(out.exists())

    def test_real_registry_and_workers_json_integration(self) -> None:
        """Oracle: real deploy/units.json + pm-stack/platform/workers.json seeds >= 15 valid worker baselines with normalized IDs and LedgerDiagnostic shape."""
        empty_ledger = _write_json(self.tmp / "empty-ledger.json", _ledger())
        out = self.tmp / "deploy-records.json"
        res = self._run_cli(
            "--registry",
            str(REAL_REGISTRY),
            "--workers-json",
            str(REAL_WORKERS),
            "--ledger-records",
            str(empty_ledger),
            "--out",
            str(out),
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        doc = json.loads(out.read_text(encoding="utf-8"))
        self.assertEqual(doc["schema"], "deploy-records/v1")
        self.assertIsNone(doc["ledger_tip"])
        self.assertGreaterEqual(len(doc["units"]), 15)

        reg = json.loads(REAL_REGISTRY.read_text(encoding="utf-8"))
        kinds = {u["id"]: u["kind"] for u in reg["units"]}
        for uid, rec in doc["units"].items():
            self.assertEqual(kinds[uid], "worker", f"{uid} must map to a worker unit")
            lr = rec["last_released"]
            self.assertRegex(lr["sha"], RE_SHA40)
            self.assertNotEqual(lr["sha"], "0" * 40)
            self.assertIsNone(lr["input_hash"])
            self.assertEqual(lr["tag"], "workers-json-baseline")
            self.assertTrue(lr["at"].endswith("Z"))

        self.assertIn("atlas-search-worker", doc["units"])
        self.assertIn("mcpx-worker", doc["units"])
        self.assertNotIn("mcpx", doc["units"])
        self.assertNotIn("id-launchpad", doc["units"])

        for diag in doc["diagnostics"]:
            self.assertEqual(set(diag.keys()), {"code", "unit", "detail"})
            self.assertIsInstance(diag["code"], str)
            self.assertIsInstance(diag["detail"], str)

    def test_determinism_under_shuffled_inputs_pbt(self) -> None:
        """Oracle (seeded PBT): output JSON bytes are invariant across random permutations of workers and releases."""
        rng = random.Random(28197)
        reg = _registry(
            [
                ("alpha", "worker", None),
                (
                    "atlas-search-worker",
                    "worker",
                    [{"type": "cf-worker", "id": "atlas-search"}],
                ),
                ("mcpx-worker", "worker", [{"type": "cf-worker", "id": "mcpx"}]),
                ("mcpx", "binary", []),
                ("fleet", "binary", []),
                ("id-launchpad", "android", []),
                ("pm-console-android", "android", []),
            ]
        )
        base_workers = [
            {"name": "alpha", "lastDeployedCommit": _sha("1")},
            {"name": "atlas-search", "lastDeployedCommit": _sha("2")},
            {"name": "mcpx", "lastDeployedCommit": _sha("3")},
            {"name": "ignored", "lastDeployedCommit": None},
        ]
        base_releases = [
            {
                "tag_name": "fleet/v1.0.0",
                "draft": False,
                "target_commitish": _sha("4"),
                "published_at": "2026-12-10T00:00:00Z",
            },
            {
                "tag_name": "fleet/v1.1.0",
                "draft": False,
                "target_commitish": _sha("5"),
                "published_at": "2026-12-10T00:00:00Z",
            },
            {
                "tag_name": "fleet-static-99",
                "draft": False,
                "target_commitish": _sha("6"),
                "published_at": "2026-12-20T00:00:00Z",
            },
            {
                "tag_name": "mcpx/v0.1.0",
                "draft": False,
                "target_commitish": _sha("7"),
                "published_at": "2026-12-11T00:00:00Z",
            },
            {
                "tag_name": "id-launchpad-v0.2.0",
                "draft": False,
                "target_commitish": _sha("8"),
                "created_at": "2026-12-12T00:00:00Z",
            },
            {
                "tag_name": "pm-console-android-v0.3.0",
                "draft": False,
                "target_commitish": _sha("9"),
                "published_at": "2026-12-13T00:00:00Z",
            },
        ]
        baseline = json.dumps(
            sdb.seed_baselines(
                reg,
                {"checked": "2026-11-23", "workers": base_workers},
                _ledger(),
                base_releases,
            ),
            indent=2,
            sort_keys=True,
        )
        for _ in range(25):
            w_copy = list(base_workers)
            r_copy = list(base_releases)
            rng.shuffle(w_copy)
            rng.shuffle(r_copy)
            candidate = json.dumps(
                sdb.seed_baselines(
                    reg,
                    {"checked": "2026-11-23", "workers": w_copy},
                    _ledger(),
                    r_copy,
                ),
                indent=2,
                sort_keys=True,
            )
            self.assertEqual(candidate, baseline)


if __name__ == "__main__":
    unittest.main()
