#!/usr/bin/env python3
"""Guard the dated #6581 live-retention measurement.

Oracle: the receipt must preserve the observed read-only query results and
must not claim the live retention obligations passed from incomplete data.
This test performs no network or database access.
"""

from pathlib import Path
import unittest


DOC = Path("doc/2026-12-10_6581_retention-live-audit.md")


class RetentionLiveAuditTests(unittest.TestCase):
    def test_receipt_records_the_read_only_measurements(self):
        text = DOC.read_text()
        for value in (
            "2026-12-10T11:37:47Z",
            "46,761",
            "2026-10-30T18:47:43.959762+00:00",
            "2026-11-26T22:50:49Z",
            "cover only 28 dates",
            "| 22 | 2026-11-06T12:23:10.595214+00:00",
            "2026-11-07T04:07:12.425729+00:00",
        ):
            self.assertIn(value, text)
        self.assertIn("turso db shell fleet-platform", text)
        self.assertIn("turso db shell fleet-mirror", text)

    def test_receipt_does_not_infer_retention_or_cutover_success(self):
        text = " ".join(DOC.read_text().lower().split())
        self.assertIn("does not establish 90-day hot-window coverage", text)
        self.assertIn("does not establish mirror backup-of-record routing", text)
        self.assertIn("the issue remains open", text)
        self.assertIn("no production writes, export, prune, or restore was run", text)


if __name__ == "__main__":
    unittest.main()
