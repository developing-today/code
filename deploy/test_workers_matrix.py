#!/usr/bin/env python3
"""Stdlib verification test for deploy/workers-migration-matrix.json.

Checks:
  (a) Every `worker` and `record-only` unit in deploy/units.json appears
      exactly once in deploy/workers-migration-matrix.json.
  (b) Every referenced wrangler_config, current_workflow, secondary_workflow,
      and companion_configs path exists on disk; all tracked wrangler config
      files (outside doc/, pkgs/wrangler/, pkgs/cf/) are accounted for.
  (c) Zero secret values appear (secret names only, strict UPPER_SNAKE_CASE,
      no token/key/PEM/JWT/Bearer patterns anywhere in the matrix JSON).
  (d) Deterministic sorted ordering across arrays and counts consistency.
  (e) Required schema keys, valid family enum values, and parity of
      last_deployed_commit with pm-stack/platform/workers.json.

Oracle: deploy/units.json, pm-stack/platform/workers.json, git ls-files,
and the repo filesystem.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import unittest
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MATRIX_PATH = REPO_ROOT / "deploy/workers-migration-matrix.json"
UNITS_PATH = REPO_ROOT / "deploy/units.json"
WORKERS_JSON_PATH = REPO_ROOT / "pm-stack/platform/workers.json"

REQUIRED_KEYS = {
    "unit_id",
    "family",
    "wrangler_config",
    "current_workflow",
    "uses_versions_api",
    "health_url",
    "version_expect_field",
    "last_deployed_commit",
    "secrets_referenced",
    "target_adapter",
    "migration_issue",
    "migration_action",
    "status",
    "notes",
}

VALID_FAMILIES = {
    "a-wrapper",
    "b-bespoke",
    "c-unregistered",
    "d-external",
    "e-baseline-missing",
}

WORKERS_JSON_ALIAS = {
    "atlas-search-worker": "atlas-search",
    "id-launchpad-worker": "id-launchpad",
    "mcpx-worker": "mcpx",
}

SECRET_NAME_RE = re.compile(r"^[A-Z][A-Z0-9_]*$")
SHA40_RE = re.compile(r"^[0-9a-f]{40}$")
SECRET_VALUE_PATTERNS = [
    re.compile(r"ghp_[A-Za-z0-9]{20,}"),
    re.compile(r"github_pat_[A-Za-z0-9_]{20,}"),
    re.compile(r"sk-[A-Za-z0-9_-]{20,}"),
    re.compile(r"AKIA[0-9A-Z]{16}"),
    re.compile(r"cfut_[A-Za-z0-9_-]{20,}"),
    re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
    re.compile(r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}"),
    re.compile(r"(?i)bearer\s+[A-Za-z0-9._-]{16,}"),
]


class TestWorkersMigrationMatrix(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.raw_matrix = MATRIX_PATH.read_text(encoding="utf-8")
        cls.matrix = json.loads(cls.raw_matrix)
        cls.units_json = json.loads(UNITS_PATH.read_text(encoding="utf-8"))
        cls.workers_json = json.loads(WORKERS_JSON_PATH.read_text(encoding="utf-8"))
        cls.entries = cls.matrix["units"]
        cls.workers_by_name = {w["name"]: w for w in cls.workers_json["workers"]}

    def test_a_every_worker_and_record_only_unit_appears_exactly_once(self) -> None:
        expected = sorted(
            u["id"]
            for u in self.units_json["units"]
            if u["kind"] in ("worker", "record-only")
        )
        entry_ids = [e["unit_id"] for e in self.entries]
        counts = Counter(entry_ids)
        dupes = [uid for uid, c in counts.items() if c > 1]
        self.assertEqual(dupes, [], f"Duplicate unit_ids in matrix: {dupes}")
        missing = sorted(set(expected) - set(entry_ids))
        self.assertEqual(
            missing, [], f"Missing units.json worker/record-only ids: {missing}"
        )

        for u in self.units_json["units"]:
            if u["kind"] in ("worker", "record-only"):
                matching = [e for e in self.entries if e["unit_id"] == u["id"]]
                self.assertEqual(len(matching), 1, u["id"])
                self.assertEqual(matching[0]["source_kind"], u["kind"], u["id"])

    def test_b_all_referenced_paths_exist_and_wrangler_configs_covered(self) -> None:
        for e in self.entries:
            uid = e["unit_id"]
            cfg = e["wrangler_config"]
            if cfg is not None:
                self.assertTrue(
                    (REPO_ROOT / cfg).is_file(),
                    f"{uid}: wrangler_config does not exist on disk: {cfg}",
                )
            wf = e["current_workflow"]
            if wf is not None:
                self.assertTrue(
                    (REPO_ROOT / wf).is_file(),
                    f"{uid}: current_workflow does not exist on disk: {wf}",
                )
            for swf in e.get("secondary_workflows", []):
                self.assertTrue(
                    (REPO_ROOT / swf).is_file(),
                    f"{uid}: secondary_workflow does not exist on disk: {swf}",
                )

        for comp in self.matrix.get("companion_configs", []):
            p = comp["path"]
            self.assertTrue(
                (REPO_ROOT / p).is_file(),
                f"companion config does not exist on disk: {p}",
            )

        tracked = subprocess.check_output(
            ["git", "ls-files", "*wrangler*"],
            cwd=REPO_ROOT,
            text=True,
        ).splitlines()
        wrangler_cfgs = {
            f
            for f in tracked
            if not f.startswith(("doc/", "pkgs/wrangler/", "pkgs/cf/"))
        }
        covered = {
            e["wrangler_config"] for e in self.entries if e["wrangler_config"]
        } | {c["path"] for c in self.matrix.get("companion_configs", [])}
        uncovered = sorted(wrangler_cfgs - covered)
        self.assertEqual(uncovered, [], f"Uncovered wrangler configs: {uncovered}")

    def test_c_no_secret_values_names_only(self) -> None:
        for pat in SECRET_VALUE_PATTERNS:
            m = pat.search(self.raw_matrix)
            self.assertIsNone(m, f"Potential secret value matched {pat.pattern!r}")

        for s in self.matrix.get("distinct_secret_names", []):
            self.assertRegex(s, SECRET_NAME_RE, f"Invalid secret name format: {s!r}")

        union_secrets: set[str] = set()
        for e in self.entries:
            uid = e["unit_id"]
            self.assertIsInstance(e["secrets_referenced"], list, uid)
            for s in e["secrets_referenced"]:
                self.assertIsInstance(s, str, uid)
                self.assertRegex(s, SECRET_NAME_RE, f"{uid}: invalid secret name {s!r}")
                self.assertNotIn(
                    "=", s, f"{uid}: secret name contains assignment: {s!r}"
                )
                self.assertNotIn(":", s, f"{uid}: secret name contains colon: {s!r}")
                union_secrets.add(s)

        self.assertEqual(
            self.matrix.get("distinct_secret_names"),
            sorted(union_secrets),
            "distinct_secret_names must equal sorted union of entry secrets_referenced",
        )

    def test_d_deterministic_sorted_ordering_and_counts(self) -> None:
        ids = [e["unit_id"] for e in self.entries]
        self.assertEqual(ids, sorted(ids), "units must be sorted by unit_id")

        comp_paths = [c["path"] for c in self.matrix.get("companion_configs", [])]
        self.assertEqual(
            comp_paths, sorted(comp_paths), "companion_configs must be sorted by path"
        )

        for list_key in ("baseline_missing_unit_ids", "distinct_secret_names"):
            vals = self.matrix.get(list_key, [])
            self.assertEqual(vals, sorted(vals), f"{list_key} must be sorted")

        for e in self.entries:
            uid = e["unit_id"]
            for field in (
                "secrets_referenced",
                "secondary_workflows",
                "workflow_triggers",
                "protected_environments",
                "secondary_families",
            ):
                if field in e:
                    self.assertEqual(
                        e[field],
                        sorted(e[field]),
                        f"{uid}.{field} must be sorted",
                    )

        counts = self.matrix["counts"]
        self.assertEqual(counts["total_entries"], len(self.entries))
        self.assertEqual(
            counts["units_json_workers"],
            sum(1 for e in self.entries if e["source_kind"] == "worker"),
        )
        self.assertEqual(
            counts["units_json_record_only"],
            sum(1 for e in self.entries if e["source_kind"] == "record-only"),
        )
        self.assertEqual(
            counts["excluded_wrangler_configs"],
            sum(1 for e in self.entries if e["source_kind"] == "excluded-wrangler"),
        )
        self.assertEqual(
            counts["census_live_only"],
            sum(1 for e in self.entries if e["source_kind"] == "census-live-only"),
        )
        self.assertEqual(
            counts["companion_configs"], len(self.matrix["companion_configs"])
        )
        self.assertEqual(
            counts["distinct_secret_names"],
            len(self.matrix["distinct_secret_names"]),
        )
        self.assertEqual(
            counts["by_family"],
            dict(sorted(Counter(e["family"] for e in self.entries).items())),
        )
        self.assertEqual(
            counts["by_status"],
            dict(sorted(Counter(e["status"] for e in self.entries).items())),
        )

    def test_e_schema_keys_families_and_workers_json_parity(self) -> None:
        self.assertEqual(self.matrix.get("schema"), "workers-migration-matrix/v1")
        for e in self.entries:
            uid = e["unit_id"]
            missing_keys = REQUIRED_KEYS - set(e.keys())
            self.assertEqual(missing_keys, set(), f"{uid}: missing keys {missing_keys}")
            self.assertIn(
                e["family"], VALID_FAMILIES, f"{uid}: invalid family {e['family']!r}"
            )
            for sf in e.get("secondary_families", []):
                self.assertIn(
                    sf, VALID_FAMILIES, f"{uid}: invalid secondary family {sf!r}"
                )
            self.assertIsInstance(e["uses_versions_api"], bool, uid)
            self.assertIsInstance(e["migration_issue"], int, uid)
            if e["last_deployed_commit"] is not None:
                self.assertRegex(e["last_deployed_commit"], SHA40_RE, uid)

            # Verify parity with pm-stack/platform/workers.json
            wname = WORKERS_JSON_ALIAS.get(uid, uid)
            if wname in self.workers_by_name:
                expected_commit = self.workers_by_name[wname].get("lastDeployedCommit")
                self.assertEqual(
                    e["last_deployed_commit"],
                    expected_commit,
                    f"{uid}: last_deployed_commit mismatch vs workers.json ({wname})",
                )


if __name__ == "__main__":
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(TestWorkersMigrationMatrix)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    sys.exit(0 if result.wasSuccessful() else 1)
