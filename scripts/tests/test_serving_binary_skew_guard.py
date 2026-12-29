import sys, unittest

sys.path.insert(0, "scripts")
import serving_binary_skew_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_skew_unnamed(self):
        self.assertEqual(
            g.validate({**g.GOOD, "serving_build": "old", "skew_named": False}),
            ["serving-source-skew-unnamed"],
        )

    def test_sparse_scale(self):
        self.assertEqual(
            g.validate({**g.GOOD, "priority_scale": "sparse-allowlist"}),
            ["retired-sparse-priority-allowlist"],
        )

    def test_probe_range(self):
        self.assertEqual(
            g.validate({**g.GOOD, "live_probe_priority": 0}),
            ["live-probe-priority-out-of-range"],
        )

    def test_not_claimable(self):
        self.assertEqual(
            g.validate({**g.GOOD, "probe_result": "quarantined"}),
            ["in-range-priority-not-claimable-live"],
        )

    def test_no_restart(self):
        self.assertEqual(
            g.validate({**g.GOOD, "restart_after_merge": False}),
            ["serving-process-not-restarted-after-merge"],
        )

    def test_stale_reason(self):
        self.assertEqual(
            g.validate({**g.GOOD, "quarantine_reason_current": False}),
            ["stale-quarantine-reason-presented-current"],
        )

    def test_identity_missing(self):
        self.assertEqual(
            g.validate({**g.GOOD, "serving_build": ""}), ["build-identity-missing"]
        )


if __name__ == "__main__":
    unittest.main()
