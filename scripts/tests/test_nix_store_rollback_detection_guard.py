import sys, unittest

sys.path.insert(0, "scripts")
import nix_store_rollback_detection_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_unknown(self):
        self.assertEqual(g.validate({}), ["generation-unknown"])

    def test_rollback(self):
        self.assertEqual(
            g.validate({"generation_before": 11, "generation_after": 10}),
            ["generation-rolled-back-unnamed"],
        )

    def test_missing_paths(self):
        self.assertEqual(
            g.validate(
                {
                    "generation_before": 1,
                    "generation_after": 2,
                    "store_paths_missing": True,
                }
            ),
            ["store-paths-missing-unnamed"],
        )

    def test_acl(self):
        self.assertEqual(
            g.validate(
                {"generation_before": 1, "generation_after": 2, "nixbld_acl_ok": False}
            ),
            ["nixbld-acl-broken-unrepaired"],
        )

    def test_no_probe(self):
        self.assertEqual(
            g.validate(
                {
                    "generation_before": 1,
                    "generation_after": 2,
                    "daemon_restarted": True,
                }
            ),
            ["no-post-restart-probe"],
        )

    def test_stale(self):
        self.assertEqual(
            g.validate(
                {"generation_before": 1, "generation_after": 2, "probe_age_hours": 48}
            ),
            ["probe-stale"],
        )

    def test_recurrence(self):
        self.assertEqual(
            g.validate(
                {"generation_before": 1, "generation_after": 2, "recurrence": True}
            ),
            ["recurrence-not-filed"],
        )


if __name__ == "__main__":
    unittest.main()
