#!/usr/bin/env python3
"""Execute the deployed #6581 prune predicate against SQLite boundary rows."""

import re
import sqlite3
import unittest
from pathlib import Path

SOURCE = Path("pkgs/github-ci/worker/src/index.ts")


class RetentionBoundaryTests(unittest.TestCase):
    def test_actual_delete_keeps_only_hot_and_unparseable_rows(self):
        # Oracle: SQLite datetime normalization and DELETE semantics at a fixed
        # 90-day boundary; values just older are removed, exact/newer remain.
        source = SOURCE.read_text()
        match = re.search(r'CI_EVENTS_RETENTION_DELETE\s*=\s*\n?\s*"([^"]+)"', source)
        self.assertIsNotNone(match, "production retention SQL constant exists")
        sql = match.group(1).replace(
            "datetime('now', '-90 days')", "datetime(? , '-90 days')"
        )
        db = sqlite3.connect(":memory:")
        db.execute("CREATE TABLE ci_events (received_at TEXT NOT NULL)")
        db.executemany(
            "INSERT INTO ci_events VALUES (?)",
            [
                ("2026-09-14T04:16:59Z",),  # one second expired
                ("2026-09-14T04:17:00Z",),  # exact cutoff
                ("2026-09-14T04:17:01Z",),  # one second newer
                ("2026-09-14T05:17:00+01:00",),  # same instant, offset form
                ("not-a-timestamp",),  # SQLite returns NULL; fail safe, retain
            ],
        )
        db.execute(sql, ("2026-12-13T04:17:00Z",))
        remaining = [
            row[0]
            for row in db.execute(
                "SELECT received_at FROM ci_events ORDER BY received_at"
            )
        ]
        self.assertEqual(
            remaining,
            [
                "2026-09-14T04:17:00Z",
                "2026-09-14T04:17:01Z",
                "2026-09-14T05:17:00+01:00",
                "not-a-timestamp",
            ],
        )


if __name__ == "__main__":
    unittest.main()
