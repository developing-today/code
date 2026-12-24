#!/usr/bin/env python3
"""Oracle and property-based tests for scripts/reconcile_drive_patch_manifest.py.

Oracles:
- doc/living/patch-series-exchange.md r3 lifecycle rules:
  ready -> landed -> superseded and ready -> superseded.
- Immutable patch data, hashes, PR metadata, and immutable=True must never mutate.
- Strict #3352 argument parsing rejects unknown/abbreviated/conflicting flags with exit 2
  before touching disk.
- 200-trial randomized PBT mutating arbitrary immutable fields or performing illegal
  status regressions must always fail closed.
"""

from __future__ import annotations

import copy
import json
import random
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(SCRIPTS_DIR))

import reconcile_drive_patch_manifest as mod  # noqa: E402

SCRIPT = SCRIPTS_DIR / "reconcile_drive_patch_manifest.py"


def sample_manifest(*, status: str = "ready", merged_prs: list[int] | None = None) -> dict:
    return {
        "schema_version": "2.0.0",
        "layout": "exchange-flat-v1",
        "series_id": "p0-p3-tier5-hardening-v1",
        "status": status,
        "lifecycle_state": "published",
        "immutable": True,
        "total_patches": 2,
        "merged_prs": list(merged_prs or []),
        "head_commit": "d7fd38ae4c835c4921d5ed6406321b8d6c5dce7e",
        "patches": [
            {
                "number": 1,
                "filename": "0001-first.patch",
                "commit_sha": "1" * 40,
                "tree_sha": "2" * 40,
                "patch_id": "3" * 40,
                "sha256": "a" * 64,
            },
            {
                "number": 2,
                "filename": "0002-second.patch",
                "commit_sha": "4" * 40,
                "tree_sha": "5" * 40,
                "patch_id": "6" * 40,
                "sha256": "b" * 64,
            },
        ],
    }


class TestReconcileDrivePatchManifest(unittest.TestCase):
    def test_oracle_valid_r3_transitions(self) -> None:
        ready = sample_manifest()
        self.assertEqual(mod.validate_manifest_state(ready), [])

        landed = mod.transition_manifest(
            ready,
            target_status="landed",
            merged_prs=[18198],
            landed_at="2026-12-01T15:24:04Z",
        )
        self.assertEqual(landed["status"], "landed")
        self.assertEqual(landed["merged_prs"], [18198])
        self.assertEqual(landed["landed_at"], "2026-12-01T15:24:04Z")
        self.assertEqual(mod.validate_manifest_transition(ready, landed), [])

        # Idempotent / additive landed PR recording
        landed2 = mod.transition_manifest(
            landed,
            target_status="landed",
            merged_prs=[18200, 18198],
            landed_at="2026-12-01T16:00:00Z",
        )
        self.assertEqual(landed2["merged_prs"], [18198, 18200])
        self.assertEqual(mod.validate_manifest_transition(landed, landed2), [])

        sup = mod.transition_manifest(
            landed2,
            target_status="superseded",
            superseded_by="p0-p3-tier5-hardening-v2",
        )
        self.assertEqual(sup["status"], "superseded")
        self.assertEqual(mod.validate_manifest_transition(landed2, sup), [])

        direct_sup = mod.transition_manifest(
            ready, target_status="superseded", superseded_by="PR #18250"
        )
        self.assertEqual(mod.validate_manifest_transition(ready, direct_sup), [])

    def test_oracle_invalid_states_and_regressions_fail_closed(self) -> None:
        bad_ready = sample_manifest(status="ready", merged_prs=[18198])
        self.assertTrue(mod.validate_manifest_state(bad_ready))

        bad_landed = sample_manifest(status="landed", merged_prs=[])
        self.assertTrue(mod.validate_manifest_state(bad_landed))

        bad_imm = sample_manifest()
        bad_imm["immutable"] = False
        self.assertTrue(mod.validate_manifest_state(bad_imm))

        ready = sample_manifest()
        landed = mod.transition_manifest(
            ready, target_status="landed", merged_prs=[18198], landed_at="2026-12-01T15:24:04Z"
        )
        sup = mod.transition_manifest(
            landed, target_status="superseded", superseded_by="v2"
        )

        # Illegal regressions
        with self.assertRaises(ValueError):
            mod.transition_manifest(landed, target_status="ready")
        with self.assertRaises(ValueError):
            mod.transition_manifest(sup, target_status="landed", merged_prs=[18198])
        with self.assertRaises(ValueError):
            mod.transition_manifest(sup, target_status="ready")

        # Dropping recorded PR number
        dropped = copy.deepcopy(landed)
        dropped["merged_prs"] = [99999]
        self.assertTrue(mod.validate_manifest_transition(landed, dropped))

    def test_pbt_200_immutable_mutations_always_rejected(self) -> None:
        rng = random.Random(30986)
        for i in range(200):
            before = sample_manifest()
            after = mod.transition_manifest(
                before,
                target_status="landed",
                merged_prs=[1000 + i],
                landed_at="2026-12-01T15:24:04Z",
            )
            mut = rng.choice(
                [
                    "patch_sha256",
                    "patch_filename",
                    "patch_commit",
                    "drop_patch",
                    "add_patch",
                    "flip_immutable",
                    "head_commit",
                    "series_id",
                    "extra_field",
                    "remove_key",
                ]
            )
            if mut == "patch_sha256":
                after["patches"][rng.randrange(2)]["sha256"] = f"{rng.getrandbits(256):064x}"
            elif mut == "patch_filename":
                after["patches"][0]["filename"] = f"0001-tampered-{i}.patch"
            elif mut == "patch_commit":
                after["patches"][1]["commit_sha"] = f"{rng.getrandbits(160):040x}"
            elif mut == "drop_patch":
                after["patches"].pop()
            elif mut == "add_patch":
                after["patches"].append({"number": 3, "filename": "0003.patch"})
            elif mut == "flip_immutable":
                after["immutable"] = False
            elif mut == "head_commit":
                after["head_commit"] = f"{rng.getrandbits(160):040x}"
            elif mut == "series_id":
                after["series_id"] = f"tampered-{i}"
            elif mut == "extra_field":
                after[f"unexpected_{i}"] = "bad"
            elif mut == "remove_key":
                del after["layout"]
            errors = mod.validate_manifest_transition(before, after)
            self.assertTrue(errors, f"mutation {mut} was not rejected")

    def test_oracle_cli_end_to_end_and_strict_args(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "MANIFEST.json"
            out = root / "MANIFEST.landed.json"
            src.write_text(json.dumps(sample_manifest(), indent=2) + "\n", encoding="utf-8")

            c_ok = subprocess.run(
                [sys.executable, str(SCRIPT), "--check", str(src)],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(c_ok.returncode, 0, c_ok.stderr)

            tx = subprocess.run(
                [
                    sys.executable, str(SCRIPT),
                    "--mark-landed", str(src),
                    "--pr", "18198",
                    "--landed-at", "2026-12-01T15:24:04Z",
                    "--out", str(out),
                ],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(tx.returncode, 0, tx.stderr)

            vt = subprocess.run(
                [sys.executable, str(SCRIPT), "--verify-transition", str(src), str(out)],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(vt.returncode, 0, vt.stderr)

            # #3352 strict arg errors (exit 2)
            for bad_args in (
                ["--bogus"],
                ["--che", str(src)],  # allow_abbrev=False
                ["--mark-landed", str(src), "--out", str(out)],  # missing --pr
                ["--mark-landed", str(src), "--pr", "0", "--out", str(out)],
                ["--mark-landed", str(src), "--pr", "18198"],  # missing --out/--in-place
                ["--check", str(src), "--pr", "18198"],
                ["--mark-superseded", str(src), "--out", str(out)],  # missing --superseded-by
                ["--verify-transition", str(src), str(out), "--in-place"],
            ):
                bad = subprocess.run(
                    [sys.executable, str(SCRIPT), *bad_args],
                    capture_output=True, text=True, check=False,
                )
                self.assertEqual(bad.returncode, 2, f"{bad_args}: {bad.stdout} {bad.stderr}")


if __name__ == "__main__":
    unittest.main()
