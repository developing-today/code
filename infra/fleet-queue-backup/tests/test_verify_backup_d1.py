"""Oracle: the export manifest, independent counts and 24-hour recovery target."""

import os
import sys
import unittest
from datetime import datetime, timedelta, timezone
from unittest.mock import Mock

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bin"))

import verify_backup_d1


class Monitor(unittest.TestCase):
    def setUp(self):
        self.now = datetime(2026, 12, 23, tzinfo=timezone.utc)
        self.counts = dict.fromkeys(
            "tasks events leases workers lanes checkpoints repo_task_lane_ledger placement_sessions".split(),
            1,
        )
        self.meta = {"exported_at": "2026-12-23T00:00:00Z", "counts": self.counts}
        self.db = Mock(spec=["find_database", "read_meta", "counts"])
        self.db.find_database.return_value = {"uuid": "backup"}
        self.db.read_meta.return_value = self.meta
        self.db.counts.return_value = self.counts.copy()

    def test_age_boundary(self):
        for seconds in (-1, 0, 1, 86399, 86400, 86401):
            when = self.now + timedelta(seconds=seconds)
            if 0 <= seconds <= 86400:
                self.assertIn("tables=8 rows=8", verify_backup_d1.verify(self.db, when))
            else:
                with self.assertRaisesRegex(RuntimeError, "age"):
                    verify_backup_d1.verify(self.db, when)

    def test_manifest_checks_before_query(self):
        for counts in (
            {},
            dict(self.counts, tasks=0),
            dict(self.counts, leases=-1),
            dict(self.counts, **{'bad"name': 1}),
        ):
            self.meta["counts"] = counts
            with self.assertRaises(RuntimeError):
                verify_backup_d1.verify(self.db, self.now)
        self.db.counts.assert_not_called()

    def test_bad_readback_and_concurrent_export(self):
        self.db.counts.return_value["events"] += 1
        with self.assertRaisesRegex(RuntimeError, "differ"):
            verify_backup_d1.verify(self.db, self.now)
        self.db.counts.return_value = self.counts.copy()
        self.db.read_meta.side_effect = [
            self.meta,
            dict(self.meta, exported_at="other"),
        ]
        with self.assertRaisesRegex(RuntimeError, "changed"):
            verify_backup_d1.verify(self.db, self.now)


if __name__ == "__main__":
    unittest.main()
