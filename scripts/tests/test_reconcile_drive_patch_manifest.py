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


def sample_manifest(
    *, status: str = "ready", merged_prs: list[int] | None = None
) -> dict:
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
            ready,
            target_status="landed",
            merged_prs=[18198],
            landed_at="2026-12-01T15:24:04Z",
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
                after["patches"][rng.randrange(2)]["sha256"] = (
                    f"{rng.getrandbits(256):064x}"
                )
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
            src.write_text(
                json.dumps(sample_manifest(), indent=2) + "\n", encoding="utf-8"
            )

            c_ok = subprocess.run(
                [sys.executable, str(SCRIPT), "--check", str(src)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(c_ok.returncode, 0, c_ok.stderr)

            tx = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--mark-landed",
                    str(src),
                    "--pr",
                    "18198",
                    "--landed-at",
                    "2026-12-01T15:24:04Z",
                    "--out",
                    str(out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(tx.returncode, 0, tx.stderr)

            vt = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--verify-transition",
                    str(src),
                    str(out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(vt.returncode, 0, vt.stderr)

            # #3352 strict arg errors (exit 2)
            for bad_args in (
                ["--bogus"],
                ["--che", str(src)],  # allow_abbrev=False
                ["--diag", "--check", str(src)],  # allow_abbrev=False
                ["--allow-leg", "--check", str(src)],  # allow_abbrev=False
                ["--plan-s", str(src)],  # allow_abbrev=False
                [
                    "--plan-f",
                    "json",
                    "--plan-superseded",
                    str(src),
                ],  # allow_abbrev=False
                ["--mark-landed", str(src), "--out", str(out)],  # missing --pr
                ["--mark-landed", str(src), "--pr", "0", "--out", str(out)],
                [
                    "--mark-landed",
                    str(src),
                    "--pr",
                    "18198",
                ],  # missing --out/--in-place
                ["--check", str(src), "--pr", "18198"],
                ["--check", str(src), "--allow-legacy-repair"],
                ["--check", str(src), "--plan-format", "json"],
                [
                    "--mark-superseded",
                    str(src),
                    "--out",
                    str(out),
                ],  # missing --superseded-by
                [
                    "--mark-superseded",
                    str(src),
                    "--superseded-by",
                    "v2",
                    "--out",
                    str(out),
                    "--plan-format",
                    "markdown",
                ],
                [
                    "--mark-landed",
                    str(src),
                    "--pr",
                    "18198",
                    "--out",
                    str(out),
                    "--plan-format",
                    "json",
                ],
                ["--verify-transition", str(src), str(out), "--in-place"],
                ["--verify-transition", str(src), str(out), "--plan-format", "json"],
                ["--plan-superseded", str(src), "--in-place"],
                ["--plan-superseded", str(src), "--pr", "18198"],
                ["--plan-superseded", str(src), "--superseded-by", "v2"],
                ["--plan-superseded", str(src), "--landed-at", "2026-12-01T00:00:00Z"],
                ["--plan-superseded", str(src), "--allow-legacy-repair"],
                ["--plan-superseded", str(src), "--diagnose-schema"],
                ["--plan-superseded", str(src), "--plan-format", "xml"],
            ):
                bad = subprocess.run(
                    [sys.executable, str(SCRIPT), *bad_args],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(
                    bad.returncode, 2, f"{bad_args}: {bad.stdout} {bad.stderr}"
                )

    def test_oracle_schema_drift_diagnostics(self) -> None:
        clean = sample_manifest()
        clean["base_sha"] = "a" * 40
        self.assertEqual(mod.diagnose_manifest_schema(clean), [])

        warshall_like = {
            "schema_version": "exchange-flat-v1",
            "status": "ready",
            "immutable": True,
            "base_sha": "0e533db54c32960cd0d2cb60c7d7880d667bbef5",
            "patches": [],
        }
        drift = mod.diagnose_manifest_schema(warshall_like)
        self.assertTrue(
            any("schema_version" in d and "exchange-flat-v1" in d for d in drift)
        )
        self.assertTrue(any("layout missing" in d for d in drift))
        # Default strict validation remains unchanged (passes because immutable=True).
        self.assertEqual(mod.validate_manifest_state(warshall_like), [])

        launchpad_like = {
            "schema_version": "2.0.0",
            "layout": "exchange-flat-v1",
            "status": "ready",
            "base_commit": "6e9f34a8e875f9075f7596b2ef7df08e7d8bbf98",
            "patches": [],
        }
        drift_lp = mod.diagnose_manifest_schema(launchpad_like)
        self.assertTrue(any("immutable missing" in d for d in drift_lp))
        self.assertTrue(
            any(
                "base_sha missing" in d and "base_commit is present" in d
                for d in drift_lp
            )
        )
        # Default strict validation still rejects missing immutable.
        self.assertTrue(
            any("immutable" in e for e in mod.validate_manifest_state(launchpad_like))
        )

    def test_oracle_allow_legacy_repair_preserves_original_fields(self) -> None:
        launchpad_like = {
            "schema_version": "2.0.0",
            "layout": "exchange-flat-v1",
            "status": "ready",
            "base_commit": "6e9f34a8e875f9075f7596b2ef7df08e7d8bbf98",
            "patches": [{"filename": "0001.patch", "sha256": "a" * 64}],
        }
        with self.assertRaises(ValueError):
            mod.transition_manifest(
                launchpad_like,
                target_status="superseded",
                superseded_by="lane-b-launchpad-v4",
            )

        after = mod.transition_manifest(
            launchpad_like,
            target_status="superseded",
            superseded_by="lane-b-launchpad-v4",
            allow_legacy_repair=True,
        )
        self.assertEqual(after["status"], "superseded")
        self.assertEqual(after["superseded_by"], "lane-b-launchpad-v4")
        self.assertNotIn("immutable", after)  # preserved verbatim, never forged
        self.assertNotIn("base_sha", after)  # preserved verbatim, never forged
        self.assertIn("legacy_repair_note", after)
        self.assertIn("immutable missing", after["legacy_repair_note"])
        self.assertIn("base_sha missing", after["legacy_repair_note"])
        self.assertEqual(
            mod.validate_manifest_transition(
                launchpad_like, after, allow_legacy_repair=True
            ),
            [],
        )
        # Strict default verifier without allow_legacy_repair rejects it.
        self.assertTrue(mod.validate_manifest_transition(launchpad_like, after))

        # Explicit immutable=False must STILL be rejected even with allow_legacy_repair.
        mutable = sample_manifest()
        mutable["immutable"] = False
        with self.assertRaises(ValueError):
            mod.transition_manifest(
                mutable,
                target_status="superseded",
                superseded_by="v2",
                allow_legacy_repair=True,
            )

        # Clean manifest with allow_legacy_repair must not inject spurious legacy_repair_note.
        clean = sample_manifest()
        clean["base_sha"] = "a" * 40
        clean_after = mod.transition_manifest(
            clean,
            target_status="superseded",
            superseded_by="v2",
            allow_legacy_repair=True,
        )
        self.assertNotIn("legacy_repair_note", clean_after)
        tampered = copy.deepcopy(clean_after)
        tampered["legacy_repair_note"] = "should not be allowed on clean manifest"
        self.assertTrue(
            mod.validate_manifest_transition(clean, tampered, allow_legacy_repair=True)
        )

        # Malformed schema_version is preserved verbatim alongside legacy_repair_note.
        warshall = {
            "schema_version": "exchange-flat-v1",
            "status": "ready",
            "immutable": True,
            "base_sha": "0e533db54c32960cd0d2cb60c7d7880d667bbef5",
            "patches": [{"filename": "0001.patch", "sha256": "b" * 64}],
        }
        w_after = mod.transition_manifest(
            warshall,
            target_status="superseded",
            superseded_by="warshall-v2",
            allow_legacy_repair=True,
        )
        self.assertEqual(w_after["schema_version"], "exchange-flat-v1")
        self.assertIn("exchange-flat-v1", w_after["legacy_repair_note"])
        self.assertEqual(
            mod.validate_manifest_transition(
                warshall, w_after, allow_legacy_repair=True
            ),
            [],
        )
        # Mutating schema_version itself is forbidden even with allow_legacy_repair.
        w_mut = copy.deepcopy(w_after)
        w_mut["schema_version"] = "2.0.0"
        self.assertTrue(
            mod.validate_manifest_transition(warshall, w_mut, allow_legacy_repair=True)
        )

    def test_pbt_100_plan_superseded_determinism_and_invariants(self) -> None:
        rng = random.Random(27621)
        folder_mime = mod.DRIVE_FOLDER_MIME
        for trial in range(100):
            entries: list[dict] = [
                {"id": "readme", "name": "README.md", "mimeType": "text/markdown"},
                {"id": "landed", "name": "landed", "mimeType": folder_mime},
                {"id": "superseded", "name": "superseded", "mimeType": folder_mime},
                {
                    "id": f"nonver-{trial}",
                    "name": "unversioned-series",
                    "mimeType": folder_mime,
                },
            ]
            stem_count = rng.randint(2, 8)
            for s_idx in range(stem_count):
                stem = f"series-{trial}-{s_idx}"
                vers = [
                    rng.choice([1, 2, 3, 9, 10, 11]) for _ in range(rng.randint(1, 5))
                ]
                for i, ver in enumerate(vers):
                    entries.append(
                        {
                            "id": f"id-{trial}-{s_idx}-{i}",
                            "name": f"{stem}-v{ver}",
                            "mimeType": folder_mime,
                            "modifiedTime": f"2026-12-24T10:{i:02d}:00Z",
                        }
                    )

            baseline = mod.plan_superseded_folders(entries)
            shuffled = copy.deepcopy(entries)
            rng.shuffle(shuffled)
            re_run = mod.plan_superseded_folders(shuffled)
            self.assertEqual(
                json.dumps(baseline, sort_keys=True),
                json.dumps(re_run, sort_keys=True),
                f"trial {trial}: plan output depended on input order",
            )

            s = baseline["summary"]
            self.assertEqual(
                s["non_folder_entries"]
                + s["reserved_folders"]
                + s["non_versioned_folders"]
                + s["versioned_folders"]
                + s["skipped_invalid_entries"],
                s["total_listing_entries"],
            )
            self.assertEqual(
                sum(st["older_folder_count"] for st in baseline["stems"]),
                s["strictly_older_folders"],
            )
            self.assertEqual(len(baseline["candidates"]), s["strictly_older_folders"])
            self.assertEqual(
                s["unambiguous_stems"] + s["ambiguous_max_version_stems"],
                s["shadowed_stems_total"],
            )

            ambig_ids = {
                f["id"]
                for st in baseline["ambiguous_stems"]
                for f in st["max_version_folders"]
            }
            for cand in baseline["candidates"]:
                self.assertLess(cand["version"], cand["latest_version"])
                self.assertNotIn(cand["folder_id"], ambig_ids)
                if not cand["ambiguous_latest"]:
                    self.assertIsNotNone(cand["superseded_by"])
                    self.assertIsNotNone(cand["superseded_by_id"])

    def test_oracle_cli_plan_superseded_and_diagnose_schema(self) -> None:
        folder_mime = mod.DRIVE_FOLDER_MIME
        listing = [
            {"id": "rm", "name": "README.md", "mimeType": "text/markdown"},
            {"id": "ld", "name": "landed", "mimeType": folder_mime},
            {"id": "sp", "name": "superseded", "mimeType": folder_mime},
            {
                "id": "a1",
                "name": "alpha-v1",
                "mimeType": folder_mime,
                "modifiedTime": "2026-12-24T01:00:00Z",
            },
            {
                "id": "a2",
                "name": "alpha-v2",
                "mimeType": folder_mime,
                "modifiedTime": "2026-12-24T02:00:00Z",
            },
            {
                "id": "a10",
                "name": "alpha-v10",
                "mimeType": folder_mime,
                "modifiedTime": "2026-12-24T03:00:00Z",
            },
            {
                "id": "b1a",
                "name": "beta-v1",
                "mimeType": folder_mime,
                "modifiedTime": "2026-12-24T01:00:00Z",
            },
            {
                "id": "b1b",
                "name": "beta-v1",
                "mimeType": folder_mime,
                "modifiedTime": "2026-12-24T02:00:00Z",
            },
        ]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lp = root / "listing.json"
            lp.write_text(json.dumps(listing), encoding="utf-8")
            md_out = root / "plan.md"

            res_json = subprocess.run(
                [sys.executable, str(SCRIPT), "--plan-superseded", str(lp)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res_json.returncode, 0, res_json.stderr)
            plan = json.loads(res_json.stdout)
            self.assertEqual(plan["summary"]["shadowed_stems_total"], 2)
            self.assertEqual(plan["summary"]["older_folders_total"], 3)
            self.assertEqual(plan["summary"]["unambiguous_stems"], 1)
            self.assertEqual(plan["summary"]["ambiguous_max_version_stems"], 1)
            self.assertEqual(plan["summary"]["strictly_older_folders"], 2)
            self.assertEqual(
                [c["folder_name"] for c in plan["candidates"]],
                ["alpha-v1", "alpha-v2"],
            )
            self.assertTrue(
                all(c["superseded_by"] == "alpha-v10" for c in plan["candidates"])
            )

            res_md = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--plan-superseded",
                    str(lp),
                    "--plan-format",
                    "markdown",
                    "--out",
                    str(md_out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res_md.returncode, 0, res_md.stderr)
            md_text = md_out.read_text(encoding="utf-8")
            self.assertIn("Ambiguous Max-Version Stems", md_text)
            self.assertIn("alpha-v10", md_text)
            self.assertIn("beta-v1", md_text)

            # Wrapped dict format {"files": [...]} and {"items": [...]}
            for key in ("files", "items"):
                wrapped = root / f"wrapped_{key}.json"
                wrapped.write_text(json.dumps({key: listing}), encoding="utf-8")
                self.assertEqual(
                    mod.plan_superseded_folders(
                        json.loads(wrapped.read_text(encoding="utf-8"))
                    ),
                    plan,
                )

            # --diagnose-schema + --allow-legacy-repair CLI flow
            legacy = root / "legacy.json"
            legacy_out = root / "legacy.out.json"
            legacy.write_text(
                json.dumps(
                    {
                        "schema_version": "exchange-flat-v1",
                        "status": "ready",
                        "patches": [],
                    }
                ),
                encoding="utf-8",
            )
            chk = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--check",
                    str(legacy),
                    "--diagnose-schema",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(chk.returncode, 1)
            self.assertIn("schema-drift: schema_version", chk.stderr)
            self.assertIn("schema-drift: immutable missing", chk.stderr)
            self.assertIn("schema-drift: base_sha missing", chk.stderr)
            self.assertIn("schema-drift: layout missing", chk.stderr)

            tx = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--mark-superseded",
                    str(legacy),
                    "--superseded-by",
                    "legacy-v2",
                    "--allow-legacy-repair",
                    "--diagnose-schema",
                    "--out",
                    str(legacy_out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(tx.returncode, 0, tx.stderr)
            self.assertIn("schema-drift:", tx.stderr)

            vt_fail = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--verify-transition",
                    str(legacy),
                    str(legacy_out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(vt_fail.returncode, 1)

            vt_ok = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--verify-transition",
                    str(legacy),
                    str(legacy_out),
                    "--allow-legacy-repair",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(vt_ok.returncode, 0, vt_ok.stderr)

    def test_oracle_legacy_repair_note_immutable_on_drifted_manifest(self) -> None:
        # Oracle: once legacy_repair_note is recorded on a drifted manifest,
        # --verify-transition --allow-legacy-repair must reject deleting or
        # overwriting it, and transition_manifest must preserve it verbatim.
        drifted_with_note = {
            "schema_version": "exchange-flat-v1",
            "status": "landed",
            "immutable": True,
            "merged_prs": [18306],
            "base_sha": "a" * 40,
            "patches": [{"filename": "0001.patch", "sha256": "c" * 64}],
            "legacy_repair_note": "original audit note",
        }
        dropped = copy.deepcopy(drifted_with_note)
        dropped["status"] = "superseded"
        dropped["superseded_by"] = "v2"
        del dropped["legacy_repair_note"]
        errs_drop = mod.validate_manifest_transition(
            drifted_with_note, dropped, allow_legacy_repair=True
        )
        self.assertTrue(
            any("legacy_repair_note" in e for e in errs_drop),
            f"expected rejection when dropping legacy_repair_note, got {errs_drop}",
        )

        tampered = copy.deepcopy(drifted_with_note)
        tampered["status"] = "superseded"
        tampered["superseded_by"] = "v2"
        tampered["legacy_repair_note"] = "TAMPERED"
        errs_tamper = mod.validate_manifest_transition(
            drifted_with_note, tampered, allow_legacy_repair=True
        )
        self.assertTrue(
            any("legacy_repair_note" in e for e in errs_tamper),
            f"expected rejection when tampering legacy_repair_note, got {errs_tamper}",
        )

        preserved = mod.transition_manifest(
            drifted_with_note,
            target_status="superseded",
            superseded_by="v2",
            allow_legacy_repair=True,
        )
        self.assertEqual(preserved["legacy_repair_note"], "original audit note")
        self.assertEqual(
            mod.validate_manifest_transition(
                drifted_with_note, preserved, allow_legacy_repair=True
            ),
            [],
        )

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            b_path = root / "before.json"
            a_drop = root / "after_drop.json"
            a_tamp = root / "after_tamp.json"
            a_ok = root / "after_ok.json"
            b_path.write_text(json.dumps(drifted_with_note), encoding="utf-8")
            a_drop.write_text(json.dumps(dropped), encoding="utf-8")
            a_tamp.write_text(json.dumps(tampered), encoding="utf-8")
            a_ok.write_text(json.dumps(preserved), encoding="utf-8")

            for bad_after in (a_drop, a_tamp):
                res = subprocess.run(
                    [
                        sys.executable,
                        str(SCRIPT),
                        "--verify-transition",
                        str(b_path),
                        str(bad_after),
                        "--allow-legacy-repair",
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(
                    res.returncode, 1, f"{bad_after}: {res.stdout} {res.stderr}"
                )
                self.assertIn("legacy_repair_note", res.stderr)

            res_ok = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--verify-transition",
                    str(b_path),
                    str(a_ok),
                    "--allow-legacy-repair",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res_ok.returncode, 0, res_ok.stderr)

    def test_oracle_cli_empty_and_whitespace_args_exit_2_pre_io(self) -> None:
        # Oracle (#3352): empty or whitespace-only mode paths and option values
        # must exit 2 before attempting any file I/O.
        missing = "/nonexistent/must-not-read.json"
        for bad_args in (
            ["--check", ""],
            ["--check", "   "],
            ["--check", missing, "--out", ""],
            ["--check", missing, "--superseded-by", ""],
            ["--check", missing, "--landed-at", ""],
            ["--mark-landed", "", "--pr", "1", "--out", missing],
            ["--mark-landed", "   ", "--pr", "1", "--out", missing],
            ["--mark-landed", missing, "--pr", "1", "--out", ""],
            ["--mark-landed", missing, "--pr", "1", "--out", "   "],
            [
                "--mark-landed",
                missing,
                "--pr",
                "1",
                "--out",
                missing,
                "--superseded-by",
                "",
            ],
            [
                "--mark-landed",
                missing,
                "--pr",
                "1",
                "--out",
                missing,
                "--landed-at",
                "",
            ],
            ["--mark-superseded", "", "--superseded-by", "v2", "--out", missing],
            ["--mark-superseded", "   ", "--superseded-by", "v2", "--out", missing],
            ["--mark-superseded", missing, "--superseded-by", "   ", "--out", missing],
            ["--mark-superseded", missing, "--superseded-by", "v2", "--out", ""],
            [
                "--mark-superseded",
                missing,
                "--superseded-by",
                "v2",
                "--out",
                missing,
                "--landed-at",
                "",
            ],
            ["--plan-superseded", ""],
            ["--plan-superseded", "   "],
            ["--plan-superseded", missing, "--out", ""],
            ["--plan-superseded", missing, "--out", "   "],
            ["--plan-superseded", missing, "--superseded-by", ""],
            ["--verify-transition", "", missing],
            ["--verify-transition", missing, "   "],
            ["--verify-transition", missing, missing, "--out", ""],
        ):
            res = subprocess.run(
                [sys.executable, str(SCRIPT), *bad_args],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                res.returncode,
                2,
                f"expected exit 2 for {bad_args}, got {res.returncode}: {res.stdout} {res.stderr}",
            )

    def test_oracle_plan_superseded_counts_skipped_invalid_entries(self) -> None:
        # Oracle: malformed/missing/non-string/blank name entries must be
        # counted explicitly in summary.skipped_invalid_entries so partition
        # buckets always sum exactly to total_listing_entries.
        folder_mime = mod.DRIVE_FOLDER_MIME
        listing = [
            {"id": "1", "name": 123, "mimeType": folder_mime},
            {"id": "2", "name": None, "mimeType": folder_mime},
            {"id": "3", "mimeType": folder_mime},
            {"id": "4", "name": "   "},
            {"id": "5", "name": "README.md", "mimeType": "text/markdown"},
            {"id": "6", "name": "landed", "mimeType": folder_mime},
            {"id": "7", "name": "alpha-v1", "mimeType": folder_mime},
            {"id": "8", "name": "alpha-v2", "mimeType": folder_mime},
        ]
        plan = mod.plan_superseded_folders(listing)
        s = plan["summary"]
        self.assertEqual(s["skipped_invalid_entries"], 4)
        self.assertEqual(s["total_listing_entries"], 8)
        self.assertEqual(
            s["non_folder_entries"]
            + s["reserved_folders"]
            + s["non_versioned_folders"]
            + s["versioned_folders"]
            + s["skipped_invalid_entries"],
            s["total_listing_entries"],
        )
        md = mod.format_superseded_plan_markdown(plan)
        self.assertIn("Skipped invalid entries", md)
        self.assertIn("| 4 |", md)


if __name__ == "__main__":
    unittest.main()
