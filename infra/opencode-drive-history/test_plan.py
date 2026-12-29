from datetime import datetime, timezone, timedelta
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import plan


def point(n, tree="1", original=None, hour=0, paths=None):
    row = {
        "id": str(n) * 64,
        "tree": tree * 64,
        "time": (
            datetime(2026, 12, 27, 16, tzinfo=timezone.utc) + timedelta(hours=hour)
        ).isoformat(),
        "paths": sorted(plan.PATHS if paths is None else paths),
        "tags": [plan.TAG],
    }
    if original:
        row["original"] = str(original) * 64
    return row


class TestPlan(unittest.TestCase):
    def test_only_selected_full_ids_and_exact_personal_contents(self):
        source, target = [point(2), point(3, tree="7")], [point(9, tree="f")]
        personal = [point(5, hour=1), point(6, tree="8", hour=1)]
        result = plan.plan(source, target, personal, ["2" * 64, "3" * 64])
        self.assertEqual(result["copy_ids"], ("2" * 64, "3" * 64))
        self.assertEqual(result["personal_same_day_exact_tree"], 1)
        for ids in ([], ["latest"], ["2" * 8], ["4" * 64], ["2" * 64] * 2):
            with self.subTest(ids=ids), self.assertRaises(plan.Refuse):
                plan.plan(source, target, personal, ids)

    def test_covered_copy_is_a_noop_and_existing_target_must_survive(self):
        source = [point(2), point(3, tree="7"), point(8, tree="f")]
        baseline = [point(9, tree="f")]
        copied = [point(4, original=2), point(5, tree="7", original=3)]
        wanted = ["2" * 64, "3" * 64]
        self.assertEqual(
            plan.plan(source, baseline + copied, [], wanted)["copy_ids"], ()
        )
        proof = plan.verify(source, source, baseline, baseline + copied, wanted)
        self.assertEqual(proof["selected_lineage_ok"], 2)
        self.assertEqual(proof["other_source_points_visible"], 1)
        self.assertFalse(proof["whole_bucket_retirement_authorized"])
        for old_src, src, old_target, target in (
            (source, source[:-1], baseline, baseline + copied),
            (source, source, baseline, copied),
            (source, source, baseline, baseline + copied[:-1]),
            (source, source, baseline, baseline + copied + [point(6, original=2)]),
            (
                source,
                source,
                baseline,
                baseline + [point(4, tree="a", original=2), copied[1]],
            ),
        ):
            with self.assertRaises(plan.Refuse):
                plan.verify(old_src, src, old_target, target, wanted)

    def test_out_of_scope_source_is_refused(self):
        with self.assertRaises(plan.Refuse):
            plan.plan([point(2, paths=["/different/db"])], [], [], ["2" * 64])

    def test_real_selective_copy_with_read_only_source_and_populated_target(self):
        # Local synthetic repositories only. No cloud secrets or connection.
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            src = root / "source"
            dst = root / "destination"
            stage = root / "stage"
            stage.mkdir()
            main = stage / "opencode.db"
            other = stage / "opencode-local.db"
            other.write_bytes(b"second-fixture-file")
            paths = frozenset((str(main), str(other)))
            env = {
                "HOME": temp,
                "PATH": os.environ["PATH"],
                "RESTIC_PASSWORD": "fixture-only",
                "RESTIC_FROM_PASSWORD": "fixture-only",
            }

            def restic(repo, *args):
                return subprocess.run(
                    ["restic", "-r", str(repo), "--no-cache", *args],
                    env=env,
                    check=True,
                    capture_output=True,
                    text=True,
                    timeout=45,
                ).stdout

            def snapshots(repo):
                return json.loads(restic(repo, "--no-lock", "snapshots", "--json"))

            for repo in (src, dst):
                restic(repo, "init")
            for n in range(3):
                main.write_bytes(f"snapshot {n}".encode())
                restic(src, "backup", "--force", "--tag", plan.TAG, *sorted(paths))
            main.write_bytes(b"pre-existing destination point")
            restic(dst, "backup", "--tag", plan.TAG, *sorted(paths))
            source_before = snapshots(src)
            target_before = snapshots(dst)
            wanted = [
                row["id"]
                for row in sorted(source_before, key=lambda row: row["time"])[:2]
            ]
            locks = src / "locks"
            locks.chmod(0o500)
            try:
                with patch.object(plan, "PATHS", paths):
                    selected = plan.plan(source_before, target_before, [], wanted)[
                        "copy_ids"
                    ]
                    self.assertEqual(selected, tuple(wanted))
                    restic(dst, "--no-lock", "copy", "--from-repo", str(src), *selected)
                    after = snapshots(dst)
                    proof = plan.verify(
                        source_before, snapshots(src), target_before, after, wanted
                    )
                    self.assertEqual(proof["selected_lineage_ok"], 2)
                    self.assertEqual(len(after), 3)
                    self.assertEqual(
                        plan.plan(source_before, after, [], wanted)["copy_ids"], ()
                    )
                    self.assertFalse(list(locks.iterdir()))
            finally:
                locks.chmod(0o700)


if __name__ == "__main__":
    unittest.main()
