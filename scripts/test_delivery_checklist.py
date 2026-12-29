#!/usr/bin/env python3
"""Unit and property tests for `scripts/delivery_checklist.py`.

Each test names its oracle per `doc/agents/testing-doctrine.md`.
Run with: `python3 -I scripts/test_delivery_checklist.py`
"""

from __future__ import annotations

import json
import random
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT = REPO_ROOT / "scripts" / "delivery_checklist.py"
REAL_REGISTRY = REPO_ROOT / "deploy" / "units.json"

sys.path.insert(0, str(REPO_ROOT / "scripts"))
import delivery_checklist as dc  # noqa: E402

VALID_SHA = "a" * 40
VALID_DIGEST = "sha256:" + ("b" * 64)


def _sample_registry(units: list[dict] | None = None) -> dict:
    if units is None:
        units = [
            {
                "id": "alpha",
                "kind": "binary",
                "owner": "fleet",
                "depends_on": [],
                "destination": {
                    "class": "github-release",
                    "environment": "production",
                    "serialize_key": "alpha/production",
                },
                "migration": {
                    "status": "not-started",
                    "issue": 28192,
                    "exclusion_reason": None,
                },
            },
            {
                "id": "beta",
                "kind": "worker",
                "owner": "pm-stack",
                "depends_on": ["alpha"],
                "destination": {
                    "class": "cloudflare-worker",
                    "environment": "production",
                    "serialize_key": "beta/production",
                },
                "migration": {
                    "status": "wrapper",
                    "issue": 28193,
                    "exclusion_reason": None,
                },
            },
            {
                "id": "gamma",
                "kind": "record-only",
                "owner": "external",
                "depends_on": [],
                "destination": {
                    "class": "record-only",
                    "environment": "production",
                    "serialize_key": "gamma/production",
                },
                "migration": {
                    "status": "external-source",
                    "issue": 28196,
                    "exclusion_reason": None,
                },
            },
        ]
    return {
        "schema": "deploy-units/v1",
        "map_version": 1,
        "units": units,
        "exclusions": [
            {"id": "demo-poc", "reason": "Not deployed", "review_by": "2027-03-01"},
        ],
    }


def _valid_unit_record(unit: str = "alpha", **overrides) -> dict:
    rec = {
        "schema": "fleet.delivery-evidence/v1",
        "proof": "P2",
        "unit": unit,
        "sha": VALID_SHA,
        "artifact_digest": VALID_DIGEST,
        "checks": [{"name": "build-test", "conclusion": "success"}],
        "outcome": "released",
        "destination": {
            "type": "github-release",
            "env": "production",
            "ref": "alpha/v0.1.0",
        },
        "live_verify": {"method": "github-release-digest", "agrees": True},
        "timings": {"queue_s": 5, "build_s": 10, "test_s": 4, "deploy_s": 3},
        "disagreements": [],
    }
    rec.update(overrides)
    return rec


def _run_cli(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-I", str(SCRIPT), *args],
        cwd=str(REPO_ROOT),
        capture_output=True,
        text=True,
        check=False,
    )


class ArgContractTests(unittest.TestCase):
    """Oracle: #3352 strict argument contract rejects every malformed invocation with exit 2."""

    def test_unknown_flag_exits_2(self) -> None:
        r = _run_cli("--registry", str(REAL_REGISTRY), "--bogus")
        self.assertEqual(r.returncode, 2)
        self.assertIn("--bogus", r.stderr)

    def test_abbreviated_flag_exits_2(self) -> None:
        r = _run_cli("--reg", str(REAL_REGISTRY))
        self.assertEqual(r.returncode, 2)
        self.assertIn("--reg", r.stderr)

    def test_valueless_option_exits_2(self) -> None:
        r = _run_cli("--registry")
        self.assertEqual(r.returncode, 2)
        self.assertIn("--registry", r.stderr)

    def test_empty_option_value_exits_2(self) -> None:
        r = _run_cli("--registry=")
        self.assertEqual(r.returncode, 2)
        self.assertIn("--registry", r.stderr)

    def test_duplicate_option_exits_2(self) -> None:
        r = _run_cli("--registry", str(REAL_REGISTRY), "--registry", str(REAL_REGISTRY))
        self.assertEqual(r.returncode, 2)
        self.assertIn("duplicate", r.stderr)

    def test_stray_positional_exits_2(self) -> None:
        r = _run_cli("--registry", str(REAL_REGISTRY), "extra.md")
        self.assertEqual(r.returncode, 2)
        self.assertIn("extra.md", r.stderr)

    def test_out_and_check_mutually_exclusive(self) -> None:
        r = _run_cli(
            "--registry", str(REAL_REGISTRY), "--out", "a.md", "--check", "b.md"
        )
        self.assertEqual(r.returncode, 2)
        self.assertIn("mutually exclusive", r.stderr)

    def test_missing_required_registry_exits_2(self) -> None:
        r = _run_cli("--out", "a.md")
        self.assertEqual(r.returncode, 2)
        self.assertIn("--registry", r.stderr)

    def test_equals_syntax_equivalent(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            p1 = Path(td) / "a.md"
            p2 = Path(td) / "b.md"
            r1 = _run_cli("--registry", str(REAL_REGISTRY), "--out", str(p1))
            r2 = _run_cli(f"--registry={REAL_REGISTRY}", f"--out={p2}")
            self.assertEqual(r1.returncode, 0, r1.stderr)
            self.assertEqual(r2.returncode, 0, r2.stderr)
            self.assertEqual(
                p1.read_text(encoding="utf-8"), p2.read_text(encoding="utf-8")
            )

    def test_help_exits_0_and_help_with_extra_exits_2(self) -> None:
        self.assertEqual(_run_cli("--help").returncode, 0)
        self.assertEqual(
            _run_cli("--help", "--registry", str(REAL_REGISTRY)).returncode, 2
        )


class EvidenceClassificationTests(unittest.TestCase):
    """Oracle: fail-closed evidence verification never promotes unbacked records to verified."""

    def test_no_evidence_never_verified(self) -> None:
        reg = _sample_registry()
        md = dc.render_checklist(reg, {}, set(), "deploy/units.json", None)
        self.assertIn("| `alpha` |", md)
        self.assertIn("| `pending` |", md)
        self.assertIn("| `in-progress` |", md)
        self.assertIn("| `blocked-hands` |", md)
        # Summary table mentions `verified`, unit rows must all have count 0.
        self.assertIn("| `verified` | 0 |", md)

    def test_complete_valid_evidence_marks_verified(self) -> None:
        reg = _sample_registry()
        ev = {"alpha": [_valid_unit_record("alpha")]}
        status, ref = dc.classify_unit(reg["units"][0], ev, set())
        self.assertEqual(status, "verified")
        self.assertIn("P2", ref)
        self.assertIn(VALID_SHA[:7], ref)
        self.assertIn("sha256:bbbbbbbb", ref)

    def test_incomplete_or_disagreeing_evidence_never_verified(self) -> None:
        cases = [
            ("wrong outcome", {"outcome": "failed"}),
            ("carried-forward", {"outcome": "carried-forward"}),
            ("short sha", {"sha": "abc1234"}),
            ("missing digest", {"artifact_digest": None}),
            ("bad digest", {"artifact_digest": "md5:1234"}),
            ("empty checks", {"checks": []}),
            ("failed check", {"checks": [{"name": "t", "conclusion": "failure"}]}),
            ("missing live_verify", {"live_verify": None}),
            (
                "disagreeing live_verify",
                {"live_verify": {"method": "http", "agrees": False}},
            ),
            (
                "disagreement present",
                {
                    "disagreements": [
                        {"field": "sha", "claim": "a", "observed": "b", "detail": "x"}
                    ]
                },
            ),
            (
                "disagreeing tag attestation",
                {
                    "tags": [
                        {
                            "name": "alpha/v0.1.0",
                            "annotated": True,
                            "peeled_commit": VALID_SHA,
                            "attestation": {"parsed": True, "agrees": False},
                        }
                    ]
                },
            ),
        ]
        unit = _sample_registry()["units"][0]
        for label, overrides in cases:
            with self.subTest(label=label):
                rec = _valid_unit_record("alpha", **overrides)
                self.assertFalse(dc.is_verified_record(rec))
                status, _ = dc.classify_unit(unit, {"alpha": [rec]}, set())
                self.assertNotEqual(status, "verified")

    def test_blocked_proof_marks_blocked_hands(self) -> None:
        unit = _sample_registry()["units"][0]
        rec = _valid_unit_record("alpha", proof="P8", outcome="blocked")
        status, ref = dc.classify_unit(unit, {"alpha": [rec]}, {"P8"})
        self.assertEqual(status, "blocked-hands")
        self.assertIn("P8", ref)


class CheckModeAndRealRegistryTests(unittest.TestCase):
    """Oracle: bijection between deploy/units.json unit IDs and checklist table rows."""

    def test_real_registry_bijection_and_determinism(self) -> None:
        raw_reg = json.loads(REAL_REGISTRY.read_text(encoding="utf-8"))
        expected_ids = sorted(u["id"] for u in raw_reg["units"])
        self.assertEqual(len(expected_ids), 62)

        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "checklist.md"
            r1 = _run_cli("--registry", str(REAL_REGISTRY), "--out", str(out))
            self.assertEqual(r1.returncode, 0, r1.stderr)
            content1 = out.read_text(encoding="utf-8")

            r2 = _run_cli("--registry", str(REAL_REGISTRY), "--out", str(out))
            self.assertEqual(r2.returncode, 0, r2.stderr)
            self.assertEqual(content1, out.read_text(encoding="utf-8"))

            parsed_ids, err = dc._extract_checklist_unit_ids(content1)
            self.assertIsNone(err)
            self.assertEqual(parsed_ids, expected_ids)
            self.assertIn("| `verified` | 0 |", content1)

            rc = _run_cli("--check", str(out), "--registry", str(REAL_REGISTRY))
            self.assertEqual(rc.returncode, 0, rc.stderr)
            self.assertIn("62 unit ID(s)", rc.stdout)

    def test_check_catches_missing_extra_duplicate_and_tampered(self) -> None:
        reg = _sample_registry()
        with tempfile.TemporaryDirectory() as td:
            reg_path = Path(td) / "units.json"
            reg_path.write_text(json.dumps(reg), encoding="utf-8")
            out = Path(td) / "checklist.md"
            self.assertEqual(
                _run_cli("--registry", str(reg_path), "--out", str(out)).returncode, 0
            )
            base = out.read_text(encoding="utf-8")

            # Missing row
            missing_md = (
                "\n".join(
                    l for l in base.splitlines() if not l.startswith("| `alpha` |")
                )
                + "\n"
            )
            out.write_text(missing_md, encoding="utf-8")
            r = _run_cli("--check", str(out), "--registry", str(reg_path))
            self.assertEqual(r.returncode, 1)
            self.assertIn("missing unit ID(s)", r.stderr)

            # Extra row
            extra_md = base.replace(
                dc.END_MARKER,
                "| `ghost` | `worker` | `cloudflare-worker` | `x` | — | `not-started` | — | `pending` | — |\n"
                + dc.END_MARKER,
            )
            out.write_text(extra_md, encoding="utf-8")
            r = _run_cli("--check", str(out), "--registry", str(reg_path))
            self.assertEqual(r.returncode, 1)
            self.assertIn("extra unknown unit ID(s)", r.stderr)

            # Duplicate row
            dup_line = next(l for l in base.splitlines() if l.startswith("| `alpha` |"))
            dup_md = base.replace(dc.END_MARKER, dup_line + "\n" + dc.END_MARKER)
            out.write_text(dup_md, encoding="utf-8")
            r = _run_cli("--check", str(out), "--registry", str(reg_path))
            self.assertEqual(r.returncode, 1)
            self.assertIn("duplicate unit ID(s)", r.stderr)

            # Tampered status claiming verified without evidence
            tampered_md = base.replace("| `pending` | — |", "| `verified` | fake |")
            out.write_text(tampered_md, encoding="utf-8")
            r = _run_cli("--check", str(out), "--registry", str(reg_path))
            self.assertEqual(r.returncode, 1)
            self.assertIn("differs from freshly rendered", r.stderr)

    def test_permutation_invariance_property(self) -> None:
        """Oracle: checklist output is invariant under permutation of registry units."""
        rng = random.Random(28200)
        base_units = _sample_registry()["units"]
        ref_md = dc.render_checklist(
            _sample_registry(base_units), {}, set(), "u.json", None
        )
        for _ in range(25):
            perm = list(base_units)
            rng.shuffle(perm)
            got_md = dc.render_checklist(
                _sample_registry(perm), {}, set(), "u.json", None
            )
            self.assertEqual(got_md, ref_md)

    def test_evidence_cli_end_to_end(self) -> None:
        reg = _sample_registry()
        ev_doc = {
            "schema": "fleet.delivery-evidence/v1",
            "units": [_valid_unit_record("alpha")],
            "proofs": [],
        }
        with tempfile.TemporaryDirectory() as td:
            reg_path = Path(td) / "units.json"
            ev_path = Path(td) / "evidence.json"
            out = Path(td) / "checklist.md"
            reg_path.write_text(json.dumps(reg), encoding="utf-8")
            ev_path.write_text(json.dumps(ev_doc), encoding="utf-8")

            r = _run_cli(
                "--registry",
                str(reg_path),
                "--evidence",
                str(ev_path),
                "--out",
                str(out),
            )
            self.assertEqual(r.returncode, 0, r.stderr)
            text = out.read_text(encoding="utf-8")
            self.assertIn("| `verified` | 1 |", text)
            self.assertIn(VALID_SHA[:7], text)

            rc = _run_cli(
                "--check",
                str(out),
                "--registry",
                str(reg_path),
                "--evidence",
                str(ev_path),
            )
            self.assertEqual(rc.returncode, 0, rc.stderr)

    def test_invalid_schema_exits_2(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            bad = Path(td) / "bad.json"
            bad.write_text(
                json.dumps({"schema": "wrong/v0", "units": []}), encoding="utf-8"
            )
            self.assertEqual(_run_cli("--registry", str(bad)).returncode, 2)
            self.assertEqual(
                _run_cli(
                    "--registry", str(REAL_REGISTRY), "--evidence", str(bad)
                ).returncode,
                2,
            )


if __name__ == "__main__":
    unittest.main()
