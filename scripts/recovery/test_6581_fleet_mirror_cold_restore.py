#!/usr/bin/env python3
"""Guard the dated #6581 fleet-mirror cold-restore receipt.

Oracle: the recorded cold archive, restored SQLite integrity result,
per-table count comparison, and explicit evidence boundary in the
receipt. This test is offline and does not access Drive or Turso.
"""

from pathlib import Path
import unittest


DOC = Path("doc/2026-12-10_6581_fleet-mirror-cold-restore.md")


class FleetMirrorColdRestoreTests(unittest.TestCase):
    def test_receipt_records_the_restored_archive_and_live_count_match(self):
        text = DOC.read_text()
        for value in (
            "turso-20261210T093108Z-fleet-mirror.db.gz",
            "1WmOTyzIp3Vn_8K5np77iD1W_6gKSdGY1",
            "28,545,721",
            "8d55d8f3f3bf8a99a5d987d6583822156ec4735299fcf91a52f09ef34aebe6a6",
            "176,697,344",
            "e93d42a000e637fc3460e7b5348d594df542091e39e7b095238b5bb529e45e81",
            "`PRAGMA integrity_check` | `ok`",
            "| Drive restore | 24 | 222,761 |",
            "| Active `fleet-mirror` | 24 | 222,761 |",
            "Per-table row-count differences | 0",
            "2026-11-07T04:07:12.425729+00:00",
        ):
            self.assertIn(value, text)

    def test_receipt_preserves_the_limit_of_row_count_parity(self):
        text = " ".join(DOC.read_text().lower().split())
        self.assertIn("does not compare row values or schema definitions", text)
        self.assertIn(
            "does not establish parity with the removed supabase source", text
        )
        self.assertIn(
            "does not prove the backup-of-record routing decision at cutover", text
        )
        self.assertIn(
            "the remaining #6581 retention acceptance criterion stays open", text
        )


if __name__ == "__main__":
    unittest.main()
