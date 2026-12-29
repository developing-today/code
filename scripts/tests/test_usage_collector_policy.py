import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from usage_collector_policy import *


class T(unittest.TestCase):
    def test_modal_percent(self):
        r = modal_record(
            credits_used=15, credits_total=30, measured_at=0, source="console-read"
        )
        self.assertEqual(r["percent_used"], 50.0)

    def test_modal_api_source_refused(self):
        with self.assertRaises(CollectorError):
            modal_record(credits_used=1, credits_total=30, measured_at=0, source="api")

    def test_modal_over_total_refused(self):
        with self.assertRaises(CollectorError):
            modal_record(
                credits_used=31, credits_total=30, measured_at=0, source="console-read"
            )

    def test_bws_count_only(self):
        r = bitwarden_record(
            secrets_count=2, projects_count=1, measured_at=0, source="bws-count"
        )
        self.assertEqual(r["cadence"], "weekly")

    def test_bws_names_refused(self):
        with self.assertRaises(CollectorError):
            bitwarden_record(
                secrets_count=2,
                projects_count=1,
                measured_at=0,
                source="bws-count",
                extra={"names": ["x"]},
            )

    def test_stale_renders_stale(self):
        r = bitwarden_record(
            secrets_count=2, projects_count=1, measured_at=0, source="bws-count"
        )
        self.assertEqual(render(r, 8 * 86400)["freshness"], "stale")

    def test_snapshot_duplicate_refused(self):
        r = modal_record(
            credits_used=1, credits_total=30, measured_at=0, source="console-read"
        )
        with self.assertRaises(CollectorError):
            snapshot([r, r], 1)


if __name__ == "__main__":
    unittest.main()
