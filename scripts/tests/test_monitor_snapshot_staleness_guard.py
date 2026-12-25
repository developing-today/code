import sys, unittest

sys.path.insert(0, "scripts")
import monitor_snapshot_staleness_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_stale_current(self):
        self.assertEqual(
            g.validate({**g.GOOD, "snapshot_age_s": 7200}),
            ["stale-snapshot-presented-current"],
        )

    def test_age_unknown(self):
        self.assertEqual(
            g.validate({k: v for k, v in g.GOOD.items() if k != "snapshot_age_s"}),
            ["snapshot-age-unknown"],
        )

    def test_digest_unchecked(self):
        self.assertEqual(
            g.validate({**g.GOOD, "digest_checked": False}), ["digest-not-checked"]
        )

    def test_mismatch_no_action(self):
        self.assertEqual(
            g.validate({**g.GOOD, "digest_match": False, "mismatch_action": "ignore"}),
            ["digest-mismatch-no-action"],
        )

    def test_partial_complete(self):
        self.assertEqual(
            g.validate({**g.GOOD, "fetch_complete": False, "presented_as": "complete"}),
            ["partial-fetch-presented-complete"],
        )

    def test_page_contradiction(self):
        self.assertEqual(
            g.validate({**g.GOOD, "pages_fetched": 2}),
            ["page-count-contradicts-complete"],
        )

    def test_clock_unrecorded(self):
        self.assertEqual(
            g.validate({**g.GOOD, "clock_source": "guess"}), ["clock-source-unrecorded"]
        )


if __name__ == "__main__":
    unittest.main()
