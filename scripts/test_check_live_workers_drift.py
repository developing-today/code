#!/usr/bin/env python3
"""Unit and property tests for scripts/check_live_workers_drift.py.

Oracles:
  - Strict argument contract (#3352): unknown, abbreviated, duplicate, missing
    source, conflicting source flags, and stray positional arguments exit 2.
  - Set-partition invariant (PBT): for any finite list of live Worker names,
    accounted + unaccounted == sorted unique live names, with zero overlap.
  - Mapping precedence: unit_id > live_resources (cf-worker) > exclusions.
  - Fail-closed flag: --fail-on-unaccounted exits 1 iff unaccounted > 0.
"""

from __future__ import annotations

import json
import random
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "check_live_workers_drift.py"
REPO_ROOT = SCRIPT.parent.parent


def _run(
    *args: str, env: dict[str, str] | None = None
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-I", str(SCRIPT), *args],
        capture_output=True,
        text=True,
        env=env,
        check=False,
    )


def _sample_registry() -> dict:
    return {
        "schema": "deploy-units/v1",
        "units": [
            {"id": "alpha", "live_resources": []},
            {
                "id": "beta-worker",
                "live_resources": [
                    {"type": "cf-worker", "id": "beta", "iac": "unmanaged"}
                ],
            },
            {
                "id": "id-mail",
                "live_resources": [
                    {"type": "cf-worker", "id": "mail", "iac": "unmanaged"}
                ],
            },
        ],
        "exclusions": [
            {"id": "legacy-one", "reason": "retired", "review_by": "2027-03-01"},
        ],
    }


class TestCheckLiveWorkersDrift(unittest.TestCase):
    def test_strict_argument_contract_exit_2(self) -> None:
        cases = [
            (),
            ("--unknown",),
            ("--live-json", "/tmp/x", "--live-workers"),
            ("--live-js", "/tmp/x"),
            ("--live-json", "/tmp/a", "--live-json", "/tmp/b"),
            ("--live-workers", "stray"),
            ("--fail-on-unaccounted", "--fail-on-unaccounted", "--live-workers"),
        ]
        for args in cases:
            with self.subTest(args=args):
                res = _run(*args)
                self.assertEqual(
                    res.returncode,
                    2,
                    f"{args}: stdout={res.stdout} stderr={res.stderr}",
                )

    def test_missing_env_for_live_workers_exit_2(self) -> None:
        res = _run("--live-workers", env={"PATH": "/usr/bin:/bin"})
        self.assertEqual(res.returncode, 2)

    def test_all_accounted_exits_0_and_writes_report(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            reg = Path(tmp) / "units.json"
            live = Path(tmp) / "live.json"
            out = Path(tmp) / "report.json"
            reg.write_text(json.dumps(_sample_registry()), encoding="utf-8")
            live.write_text(
                json.dumps(
                    {
                        "success": True,
                        "result": [
                            {"id": "alpha"},
                            {"id": "beta"},
                            {"id": "mail"},
                            {"id": "legacy-one"},
                        ],
                    }
                ),
                encoding="utf-8",
            )
            res = _run(
                "--registry",
                str(reg),
                "--live-json",
                str(live),
                "--fail-on-unaccounted",
                "--out",
                str(out),
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            doc = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(doc["schema"], "fleet-live-workers-drift/v1")
            self.assertTrue(doc["ok"])
            self.assertEqual(
                doc["counts"],
                {
                    "live_total": 4,
                    "accounted": 4,
                    "unaccounted": 0,
                    "unit": 1,
                    "live_resource": 2,
                    "exclusion": 1,
                },
            )

    def test_unaccounted_fails_only_when_flag_set(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            reg = Path(tmp) / "units.json"
            live = Path(tmp) / "live.json"
            out = Path(tmp) / "report.json"
            reg.write_text(json.dumps(_sample_registry()), encoding="utf-8")
            live.write_text(json.dumps(["alpha", "mystery-worker"]), encoding="utf-8")

            r_warn = _run(
                "--registry", str(reg), "--live-json", str(live), "--out", str(out)
            )
            self.assertEqual(r_warn.returncode, 0, r_warn.stderr)
            doc = json.loads(out.read_text(encoding="utf-8"))
            self.assertFalse(doc["ok"])
            self.assertEqual(doc["unaccounted"], ["mystery-worker"])

            r_fail = _run(
                "--registry",
                str(reg),
                "--live-json",
                str(live),
                "--fail-on-unaccounted",
            )
            self.assertEqual(r_fail.returncode, 1)
            self.assertIn("mystery-worker", r_fail.stdout)

    def test_property_partition_invariant(self) -> None:
        sys.path.insert(0, str(SCRIPT.parent))
        import check_live_workers_drift as mod

        reg = _sample_registry()
        pool = [
            "alpha",
            "beta",
            "mail",
            "legacy-one",
            "x-1",
            "x-2",
            "x-3",
            "orphan-a",
            "orphan-b",
        ]
        rng = random.Random(42)
        for _ in range(50):
            sample = [rng.choice(pool) for _ in range(rng.randint(0, 12))]
            doc = mod.compute_drift(reg, sample)
            acct_ids = {r["id"] for r in doc["accounted"]}
            unacct_ids = set(doc["unaccounted"])
            self.assertEqual(acct_ids & unacct_ids, set())
            self.assertEqual(sorted(acct_ids | unacct_ids), sorted(set(sample)))
            self.assertEqual(doc["counts"]["live_total"], len(set(sample)))
            self.assertEqual(doc["ok"], len(unacct_ids) == 0)

    def test_repo_registry_loads_cleanly(self) -> None:
        reg = REPO_ROOT / "deploy/units.json"
        if not reg.is_file():
            self.skipTest("deploy/units.json absent")
        with tempfile.TemporaryDirectory() as tmp:
            live = Path(tmp) / "live.json"
            live.write_text(json.dumps([]), encoding="utf-8")
            res = _run(
                "--registry",
                str(reg),
                "--live-json",
                str(live),
                "--fail-on-unaccounted",
            )
            self.assertEqual(res.returncode, 0, res.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
